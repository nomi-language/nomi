//go:build !js

package goside

import (
	"strings"
	"testing"
	"time"
)

// A timestamptz outside the years an Instant holds is refused, naming the
// column and the value, rather than wrapped by UnixNano into a moment in
// another century; one inside crosses as its nanoseconds.
func TestTimestamptzPastAnInstantIsRefused(t *testing.T) {
	for _, at := range []time.Time{
		time.Date(9999, 12, 31, 23, 59, 59, 0, time.UTC),
		time.Date(1600, 1, 1, 0, 0, 0, 0, time.UTC),
	} {
		_, err := scalar(at, 0, "expires_at")
		if err == nil || !strings.Contains(err.Error(), "the column `expires_at` holds "+at.Format(time.RFC3339Nano)) {
			t.Errorf("%v: %v", at, err)
		}
	}
	at := time.Date(2262, 4, 11, 0, 0, 0, 0, time.UTC)
	c, err := scalar(at, 0, "expires_at")
	if err != nil || c.Kind != KindTimestamptz || c.Int != at.UnixNano() {
		t.Errorf("%v: %+v, %v", at, c, err)
	}
}
