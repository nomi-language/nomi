package cldrgen

import (
	"bytes"
	"math/big"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/cldrdata"
)

func TestGeneratedRootIsCurrent(t *testing.T) {
	want, err := Generate("data")
	if err != nil {
		t.Fatalf("generation fails: %v", err)
	}
	got, err := os.ReadFile(filepath.Join("..", "cldrdata", OutputFile))
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(got, want) {
		t.Fatalf("internal/cldrdata/%s is stale (%d bytes checked in, %d generated); run "+
			"`go generate ./internal/cldrdata` from the repository root", OutputFile, len(got), len(want))
	}
}

// Every `@integer` and `@decimal` sample CLDR gives for a category selects
// that category under the embedded rules, in every locale, cardinal and
// ordinal.
func TestEverySampleSelectsItsCategory(t *testing.T) {
	src, err := Read("data")
	if err != nil {
		t.Fatal(err)
	}
	root := cldrdata.Embedded()
	if root.Version != Release {
		t.Fatalf("the embedded blob is CLDR %s, the pinned release is %s", root.Version, Release)
	}
	checked := 0
	for _, kind := range []struct {
		name   string
		rules  map[string][]Rule
		lookup func(string) (*cldrdata.RuleSet, bool)
	}{{"cardinal", src.Cardinal, root.Cardinal}, {"ordinal", src.Ordinal, root.Ordinal}} {
		for locale, rules := range kind.rules {
			set, ok := kind.lookup(locale)
			if !ok {
				t.Errorf("%s %s: no rule set in the blob", kind.name, locale)
				continue
			}
			for _, r := range rules {
				for _, sample := range append(append([]string(nil), r.Integer...), r.Decimal...) {
					for _, value := range expandSample(t, sample) {
						ops, err := cldrdata.ParseOperands(value)
						if err != nil {
							t.Fatalf("%s %s: sample %q: %v", kind.name, locale, value, err)
						}
						if got := set.Select(ops); got != r.Category {
							t.Errorf("%s %s: %s selects %s, CLDR's sample says %s", kind.name, locale, value, got, r.Category)
						}
						checked++
					}
				}
			}
		}
	}
	if checked < 10000 {
		t.Fatalf("checked only %d samples; the sample reader is not reading the data", checked)
	}
	t.Logf("checked %d samples", checked)
}

// expandSample lists the values one sample entry stands for: itself, every
// value of a range `a~b` at a's precision, or nothing for `…`.
func expandSample(t *testing.T, s string) []string {
	if s == "…" {
		return nil
	}
	lo, hi, isRange := strings.Cut(s, "~")
	if !isRange {
		return []string{s}
	}
	if strings.ContainsAny(s, "ce") {
		return []string{lo, hi}
	}
	_, frac, _ := strings.Cut(lo, ".")
	scale := len(frac)
	toInt := func(v string) *big.Int {
		n, ok := new(big.Int).SetString(strings.Replace(v, ".", "", 1), 10)
		if !ok {
			t.Fatalf("bad sample range %q", s)
		}
		return n
	}
	a, b := toInt(lo), toInt(hi)
	if _, hiFrac, _ := strings.Cut(hi, "."); len(hiFrac) != scale {
		t.Fatalf("sample range %q mixes precisions", s)
	}
	var out []string
	for n := a; n.Cmp(b) <= 0; n = new(big.Int).Add(n, big.NewInt(1)) {
		digits := n.String()
		if scale > 0 {
			digits = strings.Repeat("0", max(0, scale+1-len(digits))) + digits
			digits = digits[:len(digits)-scale] + "." + digits[len(digits)-scale:]
		}
		out = append(out, digits)
	}
	return out
}

func TestOperands(t *testing.T) {
	for _, c := range []struct {
		in         string
		i, f, t    string
		v, w, e    int
		nIsInteger bool
	}{
		{"1", "1", "0", "0", 0, 0, 0, true},
		{"1.0", "1", "0", "0", 1, 0, 0, true},
		{"1.50", "1", "50", "5", 2, 1, 0, false},
		{"-12.034", "12", "34", "34", 3, 3, 0, false},
		{"0.010", "0", "10", "1", 3, 2, 0, false},
		{"123456789012345678901234567890.25", "123456789012345678901234567890", "25", "25", 2, 2, 0, false},
		{"1.1c6", "1100000", "0", "0", 0, 0, 6, true},
		{"1.0000001c6", "1000000", "1", "1", 1, 1, 6, false},
	} {
		o, err := cldrdata.ParseOperands(c.in)
		if err != nil {
			t.Fatalf("%s: %v", c.in, err)
		}
		if o.I != c.i || o.FDigits() != c.f || o.TDigits() != c.t || o.V() != c.v || o.W() != c.w || o.E != c.e {
			t.Errorf("%s: got i=%s f=%s t=%s v=%d w=%d e=%d", c.in, o.I, o.FDigits(), o.TDigits(), o.V(), o.W(), o.E)
		}
	}
	for _, bad := range []string{"", "1.2.3", "abc", ".5", "1c", "1e-3"} {
		if _, err := cldrdata.ParseOperands(bad); err == nil {
			t.Errorf("%q: parsed, want an error", bad)
		}
	}
}
