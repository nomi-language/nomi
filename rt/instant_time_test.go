package rt

import (
	"math"
	"math/big"
	"testing"
	"time"
)

// InstantTimeOf keeps the moment of every Instant a program names, past
// UnixNano's 64 bits and before the epoch, and clamps only past 2^62
// seconds, where time.Unix's own arithmetic would wrap.
func TestInstantTimeOf_KeepsTheMoment(t *testing.T) {
	big70 := BigIntOf(new(big.Int).Lsh(big.NewInt(1), 70))
	for _, tc := range []struct {
		ns   Int
		want time.Time
	}{
		{SmallInt(0), time.Unix(0, 0).UTC()},
		{SmallInt(-1), time.Unix(-1, 999_999_999).UTC()},
		{SmallInt(math.MaxInt64), time.Unix(0, math.MaxInt64).UTC()},
		{big70, time.Unix(1_180_591_620_717, 411_303_424).UTC()},
	} {
		if got := InstantTimeOf(tc.ns); !got.Equal(tc.want) {
			t.Errorf("InstantTimeOf(%s) = %v, want %v", tc.ns, got, tc.want)
		}
	}
	huge := BigIntOf(new(big.Int).Lsh(big.NewInt(1), 200))
	if got := InstantTimeOf(huge); !got.Equal(time.Unix(1<<62, 0)) {
		t.Errorf("InstantTimeOf(2^200) = %v, want the clamp at 2^62 seconds", got)
	}
}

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
