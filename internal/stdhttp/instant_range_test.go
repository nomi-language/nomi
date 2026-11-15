package stdhttp

import (
	"crypto/x509"
	"math/big"
	"net/http"
	"strings"
	"testing"
	"time"

	"github.com/nomi-language/nomi/rt"
)

// forever is a date servers send as "never", past the years Go's UnixNano
// counts (2262).
var forever = time.Date(9999, 12, 31, 23, 59, 59, 0, time.UTC)

// An HTTP date past the years UnixNano counts is refused with a reason, not
// wrapped by UnixNano into a moment in 1816.
func TestParseTime_RefusesADatePastAnInstant(t *testing.T) {
	text := forever.Format(http.TimeFormat)
	got := ParseTime(text)
	if got.Tag == rt.TagOk || !strings.Contains(got.Err, "past the years 1677 to 2262") {
		t.Errorf("ParseTime(%q) = %+v", text, got)
	}
	in := "Sun, 06 Nov 1994 08:49:37 GMT"
	if got := ParseTime(in); got.Tag != rt.TagOk || got.Ok != time.Date(1994, 11, 6, 8, 49, 37, 0, time.UTC).UnixNano() {
		t.Errorf("ParseTime(%q) = %+v", in, got)
	}
}

// A cookie expiring in 9999 crosses with no expires nanoseconds and its
// raw_expires text, as Go keeps an expiry it cannot parse, and goes back
// to Go with that expiry, so a Set-Cookie written from it keeps it.
func TestCookie_ExpiryPastAnInstantKeepsItsText(t *testing.T) {
	c, err := http.ParseSetCookie("id=7; Expires=" + forever.Format(time.RFC1123))
	if err != nil {
		t.Fatal(err)
	}
	parts := cookieParts(c)
	if parts[5] != "" || parts[6] != forever.Format(time.RFC1123) {
		t.Fatalf("expires %q, raw_expires %q", parts[5], parts[6])
	}
	back := cookieOf(parts)
	if !back.Expires.Equal(forever) {
		t.Errorf("back to Go: Expires %v, want %v", back.Expires, forever)
	}
	if s := back.String(); !strings.Contains(s, "Expires=Fri, 31 Dec 9999 23:59:59 GMT") {
		t.Errorf("Set-Cookie %q", s)
	}
}

// A certificate's validity crosses as UTC wall readings, so one valid until
// 9999-12-31, which X.509 calls "no well-defined expiration", reads as that
// date rather than a wrapped Instant.
func TestCertInfo_ValidityPastAnInstantReadsAsWritten(t *testing.T) {
	one := big.NewInt(1)
	got := certInfo(&x509.Certificate{NotBefore: time.Date(1600, 1, 1, 0, 0, 0, 0, time.UTC), NotAfter: forever, SerialNumber: one})
	if got[3] != "1600-01-01T00:00:00" || got[4] != "9999-12-31T23:59:59" {
		t.Errorf("validity %q .. %q", got[3], got[4])
	}
	zone := time.FixedZone("", 5*3600)
	got = certInfo(&x509.Certificate{NotBefore: time.Date(2026, 1, 1, 5, 0, 0, 0, zone), NotAfter: forever, SerialNumber: one})
	if got[3] != "2026-01-01T00:00:00" {
		t.Errorf("not_before %q, want the UTC reading", got[3])
	}
}
