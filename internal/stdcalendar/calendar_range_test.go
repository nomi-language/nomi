package stdcalendar

import (
	"math"
	"strings"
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
		{"zoned past a DateTime", func() {
			DateTimeCivilShiftOrTrap(rt.DateTime{Zone: "UTC"}, 1000, 0, 0, 0, 0, 0, 0)
		}, `civil shift on "UTC": invalid value: 2970-01-01T00:00:00 in UTC is past what a DateTime holds, the years 1677 to 2262`},
		{"offset months past an OffsetDateTime", func() { OffsetDateTimePlusYears(rt.OffsetDateTime{}, 1000) },
			"Date out of range: 2970-01-01T00:00:00+00:00 is past what an OffsetDateTime holds, the years 1677 to 2262"},
		{"naive between past a Duration", func() {
			NaiveDateTimeBetween(rt.NaiveDateTime{Year: 2000, Month: 1, Day: 1}, rt.NaiveDateTime{Year: 2500, Month: 1, Day: 1})
		}, "Duration out of range: from 2000-01-01T00:00:00 to 2500-01-01T00:00:00 is more than a Duration holds, about 292 years either way"},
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

// A wall reading past the years an OffsetDateTime or a DateTime holds is an
// InvalidValue, not a wrapped instant: `UnixNano` of year 3000 is undefined in Go and answered a
// moment in 1830.
func TestWallReadingPastADateTimeIsInvalid(t *testing.T) {
	y3000 := rt.NaiveDateTime{Year: 3000, Month: 1, Day: 1}
	const past = " is past what an OffsetDateTime holds, the years 1677 to 2262"
	const pastZoned = " is past what a DateTime holds, the years 1677 to 2262"
	check := func(name string, tag uint8, msg string, want string) {
		t.Helper()
		if tag != rt.TagInvalidValue || msg != want {
			t.Errorf("%s: got tag %d %q, want InvalidValue %q", name, tag, msg, want)
		}
	}
	if r := ParseOffsetDateTime("3000-01-01T00:00:00Z"); r.Tag == rt.TagOk {
		t.Errorf("Z form: accepted as %+v", r.Ok)
	} else {
		check("Z form", r.Err.Tag, r.Err.Msg, "3000-01-01T00:00:00+00:00"+past)
	}
	if r := ParseOffsetDateTime("3000-01-01T00:00:00+01:00"); r.Tag == rt.TagOk {
		t.Errorf("offset form: accepted as %+v", r.Ok)
	} else {
		check("offset form", r.Err.Tag, r.Err.Msg, "3000-01-01T00:00:00+01:00"+past)
	}
	if r := OffsetDateTimeWithOffset(y3000, 0); r.Tag == rt.TagOk {
		t.Errorf("with_offset: accepted as %+v", r.Ok)
	} else {
		check("with_offset", r.Err.Tag, r.Err.Msg, "3000-01-01T00:00:00+00:00"+past)
	}
	if r := ResolveInZone(y3000, "UTC", rt.Disambiguation{Tag: rt.TagCompatible}); r.Tag == rt.TagOk {
		t.Errorf("in_zone: accepted as %+v", r.Ok)
	} else {
		check("in_zone", r.Err.Tag, r.Err.Msg, "3000-01-01T00:00:00 in UTC"+pastZoned)
	}
	if r := ParseOffsetDateTime("2262-04-11T23:47:16Z"); r.Tag != rt.TagOk || !strings.HasPrefix(OffsetDateTimeToString(r.Ok), "2262-04-11T23:47:16") {
		t.Errorf("the last whole second an OffsetDateTime holds: %+v", r)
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
