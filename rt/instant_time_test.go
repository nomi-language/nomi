package rt

import (
	"math"
	"testing"
	"time"
)

// InstantFromTime answers the Instant of every Go time UnixNano represents,
// both ends included, and refuses one a nanosecond past either end, where
// UnixNano wraps (9999-12-31 reads as a moment in 1816).
func TestInstantFromTime_RefusesWhatUnixNanoWraps(t *testing.T) {
	for _, tc := range []struct {
		at   time.Time
		want Instant
		ok   bool
	}{
		{time.Unix(0, math.MinInt64), math.MinInt64, true},
		{time.Unix(0, math.MaxInt64), math.MaxInt64, true},
		{time.Unix(1_700_000_000, 5).In(time.FixedZone("", -5*3600)), 1_700_000_000_000_000_005, true},
		{time.Unix(0, math.MinInt64).Add(-1), 0, false},
		{time.Unix(0, math.MaxInt64).Add(1), 0, false},
		{time.Date(9999, 12, 31, 23, 59, 59, 0, time.UTC), 0, false},
		{time.Time{}, 0, false},
	} {
		got, ok := InstantFromTime(tc.at)
		if got != tc.want || ok != tc.ok {
			t.Errorf("%v: %d, %v; want %d, %v", tc.at, got, ok, tc.want, tc.ok)
		}
	}
}
