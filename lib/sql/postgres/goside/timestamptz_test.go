//go:build !js

package goside

import (
	"strings"
	"testing"
	"time"

	"github.com/jackc/pgx/v5/pgtype"
)

// A timestamptz of any year crosses as its exact nanoseconds, never
// wrapped by UnixNano into a moment in another century, and goes back as
// the same moment. A parameter past what a timestamptz holds is refused
// rather than sent wrapped.
func TestTimestamptzOfAnyYearCrosses(t *testing.T) {
	for _, tc := range []struct {
		at   time.Time
		want string
	}{
		{time.Date(9999, 12, 31, 23, 59, 59, 0, time.UTC), "253402300799000000000"},
		{time.Date(1600, 1, 1, 0, 0, 0, 0, time.UTC), "-11676096000000000000"},
		{time.Date(2026, 10, 19, 12, 30, 5, 250000000, time.UTC), "1792413005250000000"},
	} {
		c, err := scalar(tc.at, 0, "expires_at")
		if err != nil || c.Kind != KindTimestamptz || c.Text != tc.want {
			t.Errorf("%v: %+v, %v", tc.at, c, err)
			continue
		}
		back, err := param(KindTimestamptz, 0, 0, c.Text, nil)
		if err != nil || !back.(pgtype.Timestamptz).Time.Equal(tc.at) {
			t.Errorf("%v back: %+v, %v", tc.at, back, err)
		}
	}
	_, err := param(KindTimestamptz, 0, 0, "1"+strings.Repeat("0", 30), nil)
	if err == nil || !strings.Contains(err.Error(), "past what a timestamptz holds") {
		t.Errorf("an instant past a timestamptz: %v", err)
	}
}
