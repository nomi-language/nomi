package stdcalendar

import (
	"math"
	"math/big"
	"testing"

	"github.com/nomi-language/nomi/rt"
)

// calendarTrap runs f and returns the text of the rt fault it raised, or ""
// when it returned normally.
func calendarTrap(t *testing.T, f func()) (msg string) {
	t.Helper()
	defer func() {
		if p := recover(); p != nil {
			fault, ok := p.(*rt.Error)
			if !ok {
				panic(p)
			}
			msg = fault.Msg
		}
	}()
	f()
	return ""
}

// A civil shift whose counts or result pass what the calendar holds traps
// naming the reading, the shift and the limit. Each of these once answered a
// date wrapped through int64 instead.
func TestCivilShiftPastTheCalendarTraps(t *testing.T) {
	jan1 := rt.Date{Year: 2026, Month: 1, Day: 1}
	jan31 := rt.Date{Year: 2026, Month: 1, Day: 31}
	const limit = " is past what a Date holds, about 292 billion years either way"
	cases := []struct {
		name string
		f    func()
		want string
	}{
		{"days", func() { DatePlusDays(jan1, math.MaxInt64) },
			"Date out of range: 2026-01-01T00:00:00 plus 9223372036854775807 days" + limit},
		{"negative days", func() { DatePlusDays(jan1, math.MinInt64) },
			"Date out of range: 2026-01-01T00:00:00 plus -9223372036854775808 days" + limit},
		{"months", func() { DatePlusMonths(jan31, math.MaxInt64) },
			"Date out of range: 2026-01-31T00:00:00 plus 9223372036854775807 months" + limit},
		{"years times twelve", func() { DatePlusYears(jan1, 1<<62) },
			"Date out of range: 2026-01-01T00:00:00 plus 4611686018427387904 years" + limit},
		{"years past the calendar", func() { DatePlusYears(jan1, 300_000_000_000) },
			"Date out of range: 2026-01-01T00:00:00 plus 300000000000 years" + limit},
		{"hours", func() {
			CivilShift(rt.NaiveDateTime{Year: 2026, Month: 1, Day: 1, Hour: 23}, 0, 0, 0, math.MaxInt64, 0, 0, 0)
		}, "Date out of range: 2026-01-01T23:00:00 plus 9223372036854775807 hours" + limit},
		{"zoned hours", func() {
			DateTimeCivilShiftOrTrap(rt.DateTime{Zone: "UTC"}, 0, 0, 0, math.MaxInt64, 0, 0, 0)
		}, "Date out of range: 1970-01-01T00:00:00 plus 9223372036854775807 hours" + limit},
		{"zoned years past a Date", func() {
			DateTimeCivilShiftOrTrap(rt.DateTime{Zone: "UTC"}, 300_000_000_000, 0, 0, 0, 0, 0, 0)
		}, "Date out of range: 1970-01-01T00:00:00 plus 300000000000 years" + limit},
		{"offset years past a Date", func() { OffsetDateTimePlusYears(rt.OffsetDateTime{}, 300_000_000_000) },
			"Date out of range: 1970-01-01T00:00:00 plus 3600000000000 months" + limit},
		{"offset duration past a Date", func() {
			OffsetDateTimePlusNanos(rt.OffsetDateTime{}, rt.BigIntOf(new(big.Int).Exp(big.NewInt(10), big.NewInt(30), nil)))
		}, "Date out of range: 1970-01-01T00:00:00+00:00 plus 277777777777777777h46m40s" + limit},
		{"zoned duration past a Date", func() {
			DateTimePlusNanos(rt.DateTime{Zone: "UTC"}, rt.BigIntOf(new(big.Int).Exp(big.NewInt(10), big.NewInt(30), nil)))
		}, "Date out of range: 1970-01-01T00:00:00+00:00[UTC] plus 277777777777777777h46m40s" + limit},
	}
	for _, c := range cases {
		if got := calendarTrap(t, c.f); got != c.want {
			t.Errorf("%s: trapped %q, want %q", c.name, got, c.want)
		}
	}
	// The ordinary shifts beside them still answer.
	if got := DatePlusDays(jan1, 365); got != (rt.Date{Year: 2027, Month: 1, Day: 1}) {
		t.Errorf("2026-01-01 + 365 days = %+v", got)
	}
	if got := CivilShift(rt.NaiveDateTime{Year: 2026, Month: 1, Day: 31, Hour: 23}, 0, 1, 1, 1, 0, 0, -1); got != (rt.NaiveDateTime{Year: 2026, Month: 3, Day: 1, Hour: 23, Minute: 59, Second: 59, Nanosecond: 999_999_999}) {
		t.Errorf("Jan 31 23:00 + 1 month + 1 day + 1 hour - 1ns = %+v", got)
	}
	if got := DatePlusDays(jan1, -1); got != (rt.Date{Year: 2025, Month: 12, Day: 31}) {
		t.Errorf("2026-01-01 - 1 day = %+v", got)
	}
}

// An OffsetDateTime and a DateTime hold an instant of any size, so a wall
// reading past the 64 bits of nanoseconds Go's UnixNano counts (the years
// 1677 to 2262) is an ordinary value, read back exactly, where it once was an
// InvalidValue.
func TestOffsetAndZonedHoldEveryDate(t *testing.T) {
	y3000 := rt.NaiveDateTime{Year: 3000, Month: 1, Day: 1, Hour: 12, Nanosecond: 5}
	odt := OffsetDateTimeWithOffset(y3000, rt.Duration(3600*nanosPerSecond))
	if odt.Tag != rt.TagOk {
		t.Fatalf("with_offset in 3000: %+v", odt.Err)
	}
	if got := OffsetDateTimeToString(odt.Ok); got != "3000-01-01T12:00:00.000000005+01:00" {
		t.Errorf("with_offset in 3000 renders %q", got)
	}
	if got := OffsetDateTimeToString(DateTimeToOffset(rt.DateTime{InstantNanos: odt.Ok.InstantNanos, Zone: "UTC"})); got != "3000-01-01T11:00:00.000000005+00:00" {
		t.Errorf("the same instant in UTC renders %q", got)
	}
	for _, s := range []string{
		"3000-01-01T00:00:00+00:00",
		"1066-10-14T09:00:00-00:01",
		"-0001-01-01T00:00:00+00:00",
		"99999-12-31T23:59:59.999999999+14:00",
	} {
		if s[0] == '-' {
			// ParseOffsetDateTime takes four-digit years only; build it.
			r := OffsetDateTimeWithOffset(rt.NaiveDateTime{Year: -1, Month: 1, Day: 1}, 0)
			if got := OffsetDateTimeToString(r.Ok); got != "-001-01-01T00:00:00+00:00" {
				t.Errorf("year -1 renders %q", got)
			}
			continue
		}
		r := ParseOffsetDateTime(s)
		if r.Tag != rt.TagOk {
			t.Errorf("%s: %+v", s, r.Err)
			continue
		}
		if got := OffsetDateTimeToString(r.Ok); got != s {
			t.Errorf("%s renders %q", s, got)
		}
		back := OffsetDateTimeFromInstant(r.Ok.InstantNanos, r.Ok.OffsetSeconds)
		if back.Tag != rt.TagOk || OffsetDateTimeToString(back.Ok) != s {
			t.Errorf("%s from its instant: %+v", s, back)
		}
	}
	// New York's tzdb entry ends in a rule it extends forever, so a summer
	// a thousand years on keeps daylight saving, and a date before the
	// first transition reads at local mean time.
	for _, c := range []struct{ in, want string }{
		{"3026-07-04T12:00:00", "3026-07-04T12:00:00-04:00[America/New_York]"},
		{"3026-01-04T12:00:00", "3026-01-04T12:00:00-05:00[America/New_York]"},
		{"1700-01-01T00:00:00", "1700-01-01T00:00:00-04:56[America/New_York]"},
	} {
		r := ResolveInZone(mustParseNaive(t, c.in), "America/New_York", rt.Disambiguation{Tag: rt.TagReject})
		if r.Tag != rt.TagOk {
			t.Errorf("%s in New York: %+v", c.in, r.Err)
			continue
		}
		if got := DateTimeToString(r.Ok); got != c.want {
			t.Errorf("%s in New York renders %q, want %q", c.in, got, c.want)
		}
	}
	// A gap a thousand years on is still a gap.
	if r := ResolveInZone(mustParseNaive(t, "3026-03-12T02:30:00"), "America/New_York", rt.Disambiguation{Tag: rt.TagReject}); r.Tag != rt.TagErr || r.Err.Tag != rt.TagNonexistent {
		t.Errorf("2:30 on 3026's spring-forward day: %+v", r)
	}
}

// An instant whose date is past what a Date holds, about 292 billion years
// either way, is an InvalidValue at from_instant and from_instant_in.
func TestInstantPastADateIsInvalid(t *testing.T) {
	huge := rt.BigIntOf(new(big.Int).Exp(big.NewInt(10), big.NewInt(30), nil))
	const want = "the date 1000000000000000000000000000000ns from the epoch is past what a Date holds, about 292 billion years either way"
	if r := OffsetDateTimeFromInstant(huge, 0); r.Tag != rt.TagErr || r.Err.Tag != rt.TagInvalidValue || r.Err.Msg != want {
		t.Errorf("from_instant: %+v", r)
	}
	if r := DateTimeFromInstantIn(huge, "America/New_York"); r.Tag != rt.TagErr || r.Err.Tag != rt.TagInvalidValue || r.Err.Msg != want {
		t.Errorf("from_instant_in: %+v", r)
	}
	// 100 billion years on is a Date.
	far := rt.BigIntOf(new(big.Int).Mul(big.NewInt(3_155_760_000_000_000_000), big.NewInt(1_000_000_000)))
	if r := DateTimeFromInstantIn(far, "America/New_York"); r.Tag != rt.TagOk || DateTimeYear(r.Ok) != 100_002_055_400 {
		t.Errorf("100 billion years on: %+v, year %d", r, DateTimeYear(r.Ok))
	}
}

// Days between two dates counts every day, however far apart: the route
// through time.Duration saturated at about 292 years.
func TestDateDaysBetweenIsExact(t *testing.T) {
	a, b := rt.Date{Year: 2000, Month: 1, Day: 1}, rt.Date{Year: 2500, Month: 1, Day: 1}
	if got := DateDaysBetween(a, b); got != 182622 {
		t.Errorf("2000-01-01 to 2500-01-01 = %d days, want 182622", got)
	}
	if got := DateDaysBetween(b, a); got != -182622 {
		t.Errorf("2500-01-01 to 2000-01-01 = %d days, want -182622", got)
	}
	if got := DateDaysBetween(rt.Date{Year: 2024, Month: 2, Day: 28}, rt.Date{Year: 2024, Month: 3, Day: 1}); got != 2 {
		t.Errorf("2024-02-28 to 2024-03-01 = %d days, want 2", got)
	}
}

// A Duration near int64's end added to a time of day wraps around midnight
// as any other does, rather than overflowing the sum first.
func TestTimePlusAHugeDurationWrapsByTheDay(t *testing.T) {
	const dayNanos = int64(24 * 60 * 60 * 1e9)
	start := rt.Time{Hour: 23}
	startNs := int64(23 * 60 * 60 * 1e9)
	for _, d := range []int64{math.MaxInt64, math.MinInt64, math.MaxInt64 - 1} {
		want := ((startNs+d%dayNanos)%dayNanos + dayNanos) % dayNanos
		got := TimePlusDuration(start, rt.Duration(d))
		gotNs := got.Hour*3_600_000_000_000 + got.Minute*60_000_000_000 + got.Second*1_000_000_000 + got.Nanosecond
		if gotNs != want {
			t.Errorf("23:00 + %d ns = %+v (%d ns into the day), want %d", d, got, gotNs, want)
		}
	}
}

// smallNanos is an instant the test built within int64 nanoseconds.
func smallNanos(t *testing.T, ns rt.Int) int64 {
	t.Helper()
	n, ok := ns.Int64()
	if !ok {
		t.Fatalf("instant %s is past int64 nanoseconds", ns)
	}
	return n
}
