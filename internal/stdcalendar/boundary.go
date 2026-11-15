package stdcalendar

// The FFI-shaped boundary: the functions calendar.nomi's `go` selectors name
// when the semantics beside them cannot be named directly.
//
// # Why a boundary layer exists at all, and how small it had to be
//
// A bound Go function crosses through the FFI projection (`internal/ffitypes`,
// which `internal/hostgen` generates adapters from), so a type the projection
// does not carry cannot appear in a bound signature.
//
// It carries `Int` (int64), `String` (string), `Bool` (bool), `Float`
// (float64) and every struct rt declares — which is most of
// std/calendar's surface, and is why `DateToString`, `DateDaysBetween`,
// `NaiveDateTimeToDate`, `NaiveDateTimeToString`, `OffsetDateTimeToString`,
// `DateTimeToString`, `DateTimeToOffset` and the fourteen
// `OffsetDateTime*`/`DateTime*` component accessors in calendar.go are bound
// straight from the semantics with no wrapper here. A wrapper for those would
// be a function whose only content is a second name.
//
// It does not carry exactly three things, each measured rather than assumed:
//
//  1. `Result<_, E>` for E other than String. A Go `error` crosses only as
//     `Result<_, String>`. std/calendar has
//     twenty-five fallible declarations returning `Result<_, Error>`, a
//     five-variant enum whose classification callers match on. So failure
//     crosses as DATA in one of rt's five carrier structs and the Nomi facade
//     rebuilds the variant.
//
//  2. `Duration` and `Instant`. `internal/ffitypes` pins them to `time.Duration`
//     and `time.Time`, while the semantics use `rt.Duration` and `rt.Instant`.
//     MEASURED: a Go named int64 offered for a declared `Duration` is refused
//     "parameter 1 projects to Int, but Nomi declares Duration". So neither
//     type appears in a bound signature: nanoseconds cross as `Int` and the
//     facade wraps with `Duration.nanoseconds` / `Instant.from_nanos`.
//
//  3. The ten civil periods (`Years` … `Nanoseconds`). `internal/ffitypes` is a
//     closed table with no clause for a Nomi distinct over Int, so
//     `rhs: Years` is refused the same way. Each ladder rung is a NOMI body
//     that destructures its period and calls an `Int`-taking function here —
//     the shape std/calendar already used for `Add<Weeks, Date>`. The
//     semantics keep `rt.Years`, so the civil-period types stay load-bearing
//     one layer in.
//
// # Every declaration bound from Nomi is TOP-LEVEL and module-private
//
// std/random does the same, and here it also avoids two traps. A
// `host fn` carrying a `go` selector inside an impl block is a PARSE ERROR
// (`parseImplBlockBody` leaves `go` unconsumed), and an impl-owned key drops
// its module prefix (hostpair disagreement 1, still open), so a top-level
// declaration is the shape with one unambiguous key and no interaction with
// the interface-instantiation rules.
//
// # Nothing here decides a calendar rule
//
// Every function is a projection: unwrap an Int into an rt newtype, or move an
// `rt.Result`'s two arms into a carrier's three fields. A rule added here would
// be a second encoding of something calendar.go already decides, which is the
// property the whole two-file split exists to keep checkable.

import (
	"fmt"
	"math/big"
	"time"

	"github.com/nomi-language/nomi/rt"
)

// --- the carriers ----------------------------------------------------------
//
// One projection per value type. `Kind` is 0 on success, otherwise the rt error
// tag; `Reason` is that variant's payload. On failure `Value` stays the zero
// value and the facade never reads it, because it branches on Kind first.

func dateCarrier(r rt.Result[rt.Date, rt.CalendarError]) rt.CalendarDateResult {
	if r.Tag != rt.TagOk {
		return rt.CalendarDateResult{Kind: int64(r.Err.Tag), Reason: r.Err.Msg}
	}
	return rt.CalendarDateResult{Value: r.Ok}
}

func timeCarrier(r rt.Result[rt.Time, rt.CalendarError]) rt.CalendarTimeResult {
	if r.Tag != rt.TagOk {
		return rt.CalendarTimeResult{Kind: int64(r.Err.Tag), Reason: r.Err.Msg}
	}
	return rt.CalendarTimeResult{Value: r.Ok}
}

func naiveCarrier(r rt.Result[rt.NaiveDateTime, rt.CalendarError]) rt.CalendarNaiveResult {
	if r.Tag != rt.TagOk {
		return rt.CalendarNaiveResult{Kind: int64(r.Err.Tag), Reason: r.Err.Msg}
	}
	return rt.CalendarNaiveResult{Value: r.Ok}
}

func offsetCarrier(r rt.Result[rt.OffsetDateTime, rt.CalendarError]) rt.CalendarOffsetResult {
	if r.Tag != rt.TagOk {
		return rt.CalendarOffsetResult{Kind: int64(r.Err.Tag), Reason: r.Err.Msg}
	}
	return rt.CalendarOffsetResult{Value: r.Ok}
}

func zonedCarrier(r rt.Result[rt.DateTime, rt.CalendarError]) rt.CalendarZonedResult {
	if r.Tag != rt.TagOk {
		return rt.CalendarZonedResult{Kind: int64(r.Err.Tag), Reason: r.Err.Msg}
	}
	return rt.CalendarZonedResult{Value: r.Ok}
}

// --- Date ------------------------------------------------------------------

// --- counts of any size ---------------------------------------------------
//
// A count crosses as an Int of any size (rt.Int), and these define what one
// past int64 means, so no adapter refuses it.

// components is a constructor's components as int64s, or the InvalidValue
// error naming the first that passes int64, which no calendar field holds.
func components(names []string, ns ...rt.Int) ([]int64, rt.CalendarError, bool) {
	out := make([]int64, len(ns))
	for i, n := range ns {
		v, ok := n.Int64()
		if !ok {
			return nil, CalendarErr(rt.TagInvalidValue, fmt.Sprintf("%s out of range: %s", names[i], n)), false
		}
		out[i] = v
	}
	return out, rt.CalendarError{}, true
}

// whole is a shift's count of a unit of a second or more. One past int64 is
// past what a Date holds, so it traps as such a shift does (CivilShift),
// naming the count as written.
func whole(n rt.Int, reading rt.NaiveDateTime, unit string) int64 {
	v, ok := n.Int64()
	if !ok {
		rt.Trap(fmt.Sprintf("Date out of range: %s plus %s %ss %s", ISONaiveText(reading), n, unit, dateRangeText))
	}
	return v
}

// split is a count of a unit perSecond of which make a second, as whole
// seconds and the nanoseconds left over, so no product of it passes int64.
// Seconds past int64 are past what a Date holds, and trap as whole does.
func split(n rt.Int, perSecond int64, reading rt.NaiveDateTime, unit string) (seconds, nanos int64) {
	if v, ok := n.Int64(); ok {
		return v / perSecond, v % perSecond * (int64(time.Second) / perSecond)
	}
	q, r := new(big.Int).QuoRem(n.Big(), big.NewInt(perSecond), new(big.Int))
	if !q.IsInt64() {
		rt.Trap(fmt.Sprintf("Date out of range: %s plus %s %ss %s", ISONaiveText(reading), n, unit, dateRangeText))
	}
	return q.Int64(), r.Int64() * (int64(time.Second) / perSecond)
}

// BoundDateNew is `Date.new`.
func BoundDateNew(year, month, day rt.Int) rt.CalendarDateResult {
	c, e, ok := components([]string{"year", "month", "day"}, year, month, day)
	if !ok {
		return rt.CalendarDateResult{Kind: int64(e.Tag), Reason: e.Msg}
	}
	return dateCarrier(NewDate(c[0], c[1], c[2]))
}

// BoundDateParse is `Date.parse`, and it also backs the `Date"…"` typed literal
// through `impl Literal for Date`.
func BoundDateParse(s string) rt.CalendarDateResult { return dateCarrier(ParseDate(s)) }

// BoundDateAddYears is `impl Add<Years, Date>`.
func BoundDateAddYears(d rt.Date, n rt.Int) rt.Date {
	return DatePlusYears(d, rt.Years(whole(n, asNaive(d), "year")))
}

// BoundDateAddMonths is `impl Add<Months, Date>`.
func BoundDateAddMonths(d rt.Date, n rt.Int) rt.Date {
	return DatePlusMonths(d, rt.Months(whole(n, asNaive(d), "month")))
}

// BoundDateAddDays is `impl Add<Days, Date>`.
func BoundDateAddDays(d rt.Date, n rt.Int) rt.Date {
	return DatePlusDays(d, rt.Days(whole(n, asNaive(d), "day")))
}

// --- Time ------------------------------------------------------------------

// BoundTimeParse is `Time.parse`, and it also backs the `Time"…"` typed literal.
func BoundTimeParse(s string) rt.CalendarTimeResult { return timeCarrier(ParseTime(s)) }

// BoundTimeAddNanos is `impl Add<Duration, Time>`: exact elapsed time, wrapping
// around midnight, for a Duration of any length.
func BoundTimeAddNanos(t rt.Time, nanos rt.Int) rt.Time {
	if v, ok := nanos.Int64(); ok {
		return TimePlusDuration(t, rt.Duration(v))
	}
	day := new(big.Int).Mod(nanos.Big(), big.NewInt(int64(24*time.Hour)))
	return TimePlusDuration(t, rt.Duration(day.Int64()))
}

// --- NaiveDateTime ---------------------------------------------------------

// BoundNaiveNewExact is `NaiveDateTime.new_exact`: seven components, no
// defaults. The two defaults `NaiveDateTime.new` carries belong to the Nomi
// declaration that documents them, which is the whole point of the split.
func BoundNaiveNewExact(year, month, day, hour, minute, second, nanosecond rt.Int) rt.CalendarNaiveResult {
	c, e, ok := components([]string{"year", "month", "day", "hour", "minute", "second", "nanosecond"},
		year, month, day, hour, minute, second, nanosecond)
	if !ok {
		return rt.CalendarNaiveResult{Kind: int64(e.Tag), Reason: e.Msg}
	}
	return naiveCarrier(NaiveDateTimeFromComponents(c[0], c[1], c[2], c[3], c[4], c[5], c[6]))
}

// BoundNaiveParse is `NaiveDateTime.parse`, and it also backs the
// `NaiveDateTime"…"` typed literal.
func BoundNaiveParse(s string) rt.CalendarNaiveResult { return naiveCarrier(ParseNaiveDateTime(s)) }

// BoundNaiveBetweenNanos is `NaiveDateTime.between` in nanoseconds, exact at
// any distance: a Duration is an Int of any size, and two readings may be
// further apart than int64 nanoseconds count (about 292 years), so it counts
// Unix seconds, which do not wrap, rather than UnixNano, which does.
func BoundNaiveBetweenNanos(earlier, later rt.NaiveDateTime) rt.Int {
	a, b := naiveAsUTC(earlier), naiveAsUTC(later)
	nanos := new(big.Int).Mul(big.NewInt(b.Unix()-a.Unix()), big.NewInt(int64(time.Second)))
	nanos.Add(nanos, big.NewInt(int64(b.Nanosecond()-a.Nanosecond())))
	return rt.BigIntOf(nanos)
}

// BoundNaiveAddYears is `impl Add<Years, NaiveDateTime>`.
func BoundNaiveAddYears(dt rt.NaiveDateTime, n rt.Int) rt.NaiveDateTime {
	return NaiveDateTimePlusYears(dt, rt.Years(whole(n, dt, "year")))
}

// BoundNaiveAddMonths is `impl Add<Months, NaiveDateTime>`.
func BoundNaiveAddMonths(dt rt.NaiveDateTime, n rt.Int) rt.NaiveDateTime {
	return NaiveDateTimePlusMonths(dt, rt.Months(whole(n, dt, "month")))
}

// BoundNaiveAddDays is `impl Add<Days, NaiveDateTime>`.
func BoundNaiveAddDays(dt rt.NaiveDateTime, n rt.Int) rt.NaiveDateTime {
	return NaiveDateTimePlusDays(dt, rt.Days(whole(n, dt, "day")))
}

// BoundNaiveAddNanos is `impl Add<Duration, NaiveDateTime>`: the EXACT rung,
// for a Duration of any length.
func BoundNaiveAddNanos(dt rt.NaiveDateTime, nanos rt.Int) rt.NaiveDateTime {
	if v, ok := nanos.Int64(); ok {
		return NaiveDateTimePlusDuration(dt, rt.Duration(v))
	}
	seconds, rest := split(nanos, int64(time.Second), dt, "nanosecond")
	return CivilShift(dt, 0, 0, 0, 0, 0, seconds, rest)
}

// --- OffsetDateTime --------------------------------------------------------

// BoundOffsetWithOffset is `OffsetDateTime.with_offset`.
// An offset is a Duration of any length; one past int64 nanoseconds
// saturates, which is past ±18 hours either way and refused as such.
func BoundOffsetWithOffset(dt rt.NaiveDateTime, offsetNanos rt.Int) rt.CalendarOffsetResult {
	return offsetCarrier(OffsetDateTimeWithOffset(dt, rt.Duration(offsetNanos.Saturated())))
}

// BoundOffsetFromInstant is `OffsetDateTime.from_instant` and the end of
// `OffsetDateTime + Duration`. An OffsetDateTime holds its instant in 64 bits
// of nanoseconds, the years 1677 to 2262, so an instant past them faults:
// `from_instant` has answered Err for one already, and `+` documents the
// fault. The facade has checked the offset is within ±18 hours, so
// saturating it changes nothing.
func BoundOffsetFromInstant(instantNanos rt.Int, offsetNanos rt.Int) rt.OffsetDateTime {
	return OffsetDateTimeFromInstant(heldInstant(instantNanos, "an OffsetDateTime"), rt.Duration(offsetNanos.Saturated()))
}

// heldInstant is the instant ns nanoseconds from the epoch as a calendar type
// holds it, in 64 bits, and a fault naming the type past them.
func heldInstant(ns rt.Int, holder string) rt.Instant {
	n, ok := ns.Int64()
	if !ok {
		rt.Trap(fmt.Sprintf("Date out of range: %s nanoseconds from the epoch is past what %s holds, the years 1677 to 2262", ns, holder))
	}
	return rt.Instant(n)
}

// BoundOffsetParse is `OffsetDateTime.parse`, and it also backs the
// `OffsetDateTime"…"` typed literal.
func BoundOffsetParse(s string) rt.CalendarOffsetResult {
	return offsetCarrier(ParseOffsetDateTime(s))
}

// BoundOffsetAddYears is `impl Add<Years, OffsetDateTime>`.
func BoundOffsetAddYears(odt rt.OffsetDateTime, n rt.Int) rt.OffsetDateTime {
	years := whole(n, OffsetDateTimeWall(odt), "year")
	months, ok := mulInt64(years, 12)
	if !ok {
		rt.Trap(fmt.Sprintf("Date out of range: %s plus %s years %s", ISONaiveText(OffsetDateTimeWall(odt)), n, dateRangeText))
	}
	return offsetShiftMonths(odt, months)
}

// BoundOffsetAddMonths is `impl Add<Months, OffsetDateTime>`.
func BoundOffsetAddMonths(odt rt.OffsetDateTime, n rt.Int) rt.OffsetDateTime {
	return OffsetDateTimePlusMonths(odt, rt.Months(whole(n, OffsetDateTimeWall(odt), "month")))
}

// --- DateTime --------------------------------------------------------------

// BoundZonedInZone is `DateTime.in_zone_resolve`.
//
// `mode` is a Disambiguation TAG rather than the enum: rt's `Disambiguation` is
// a one-field Go struct, so the FFI would marshal it onto a Nomi STRUCT while
// std declares an enum. The facade maps the four variants onto these tags, and
// rt's constants are the other half of that pairing.
func BoundZonedInZone(dt rt.NaiveDateTime, zone string, mode int64) rt.CalendarZonedResult {
	return zonedCarrier(ResolveInZone(dt, zone, rt.Disambiguation{Tag: uint8(mode)}))
}

// BoundZonedFromInstantIn is `DateTime.from_instant_in` and the end of
// `DateTime + Duration`. A DateTime holds its instant in 64 bits of
// nanoseconds, the years 1677 to 2262, so an instant past them faults, as
// for BoundOffsetFromInstant.
func BoundZonedFromInstantIn(instantNanos rt.Int, zone string) rt.CalendarZonedResult {
	return zonedCarrier(DateTimeFromInstantIn(heldInstant(instantNanos, "a DateTime"), zone))
}

// BoundZonedWithZone is `DateTime.with_zone`.
func BoundZonedWithZone(d rt.DateTime, zone string) rt.CalendarZonedResult {
	return zonedCarrier(DateTimeWithZone(d, zone))
}

// BoundZonedParse is `DateTime.parse`, and it also backs the `DateTime"…"`
// typed literal (the RFC 9557 bracket form).
func BoundZonedParse(s string) rt.CalendarZonedResult { return zonedCarrier(ParseZonedDateTime(s)) }

// BoundZonedOffsetNanos is `impl Anchored for DateTime`'s `offset`: the UTC
// offset effective at this moment in this zone, in nanoseconds.
//
// COMPUTED rather than read, which is the difference from OffsetDateTime: a
// zoned value has to ask the tzdb what its offset is at that instant, and a
// fixed-offset value carries the answer in a field the facade reads directly.
func BoundZonedOffsetNanos(d rt.DateTime) int64 { return int64(DateTimeOffset(d)) }

// The ten DateTime civil rungs. Each shifts the WALL reading and re-resolves
// through the zone, which is the civil-versus-physical divergence std/calendar
// exists to make available: `noon Mar 7 in New York + Days(1)` is noon on
// Mar 8 (23 hours of elapsed time) while `+ Duration.hours(24)` is 1pm.

// BoundZonedAddYears is `impl Add<Years, DateTime>`.
func BoundZonedAddYears(d rt.DateTime, n rt.Int) rt.DateTime {
	return DateTimePlusYears(d, rt.Years(whole(n, zonedWall(d), "year")))
}

// BoundZonedAddMonths is `impl Add<Months, DateTime>`.
func BoundZonedAddMonths(d rt.DateTime, n rt.Int) rt.DateTime {
	return DateTimePlusMonths(d, rt.Months(whole(n, zonedWall(d), "month")))
}

// BoundZonedAddDays is `impl Add<Days, DateTime>`, and it is the rung the whole
// civil-versus-physical distinction is visible through.
func BoundZonedAddDays(d rt.DateTime, n rt.Int) rt.DateTime {
	return DateTimePlusDays(d, rt.Days(whole(n, zonedWall(d), "day")))
}

// BoundZonedAddHours is `impl Add<Hours, DateTime>`: a WALL-CLOCK hour, not
// `Duration.hours(n)`.
func BoundZonedAddHours(d rt.DateTime, n rt.Int) rt.DateTime {
	return DateTimePlusHours(d, rt.Hours(whole(n, zonedWall(d), "hour")))
}

// BoundZonedAddMinutes is `impl Add<Minutes, DateTime>`.
func BoundZonedAddMinutes(d rt.DateTime, n rt.Int) rt.DateTime {
	return DateTimePlusMinutes(d, rt.Minutes(whole(n, zonedWall(d), "minute")))
}

// BoundZonedAddSeconds is `impl Add<Seconds, DateTime>`.
func BoundZonedAddSeconds(d rt.DateTime, n rt.Int) rt.DateTime {
	return DateTimePlusSeconds(d, rt.Seconds(whole(n, zonedWall(d), "second")))
}

// BoundZonedAddMilliseconds is `impl Add<Milliseconds, DateTime>`.
func BoundZonedAddMilliseconds(d rt.DateTime, n rt.Int) rt.DateTime {
	seconds, nanos := split(n, 1_000, zonedWall(d), "millisecond")
	return DateTimeCivilShiftOrTrap(d, 0, 0, 0, 0, 0, seconds, nanos)
}

// BoundZonedAddMicroseconds is `impl Add<Microseconds, DateTime>`.
func BoundZonedAddMicroseconds(d rt.DateTime, n rt.Int) rt.DateTime {
	seconds, nanos := split(n, 1_000_000, zonedWall(d), "microsecond")
	return DateTimeCivilShiftOrTrap(d, 0, 0, 0, 0, 0, seconds, nanos)
}

// BoundZonedAddNanoseconds is `impl Add<Nanoseconds, DateTime>`.
func BoundZonedAddNanoseconds(d rt.DateTime, n rt.Int) rt.DateTime {
	seconds, nanos := split(n, int64(time.Second), zonedWall(d), "nanosecond")
	return DateTimeCivilShiftOrTrap(d, 0, 0, 0, 0, 0, seconds, nanos)
}

// zonedWall is the wall reading a shift's trap names, or the UTC one when
// the zone does not load (the shift reports that itself).
func zonedWall(d rt.DateTime) rt.NaiveDateTime {
	if wall, _, ok := DateTimeWall(d); ok {
		return wall
	}
	t := time.Unix(0, d.InstantNanos).UTC()
	return rt.NaiveDateTime{
		Year: int64(t.Year()), Month: int64(t.Month()), Day: int64(t.Day()),
		Hour: int64(t.Hour()), Minute: int64(t.Minute()),
		Second: int64(t.Second()), Nanosecond: int64(t.Nanosecond()),
	}
}
