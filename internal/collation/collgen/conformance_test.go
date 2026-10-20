package collgen

import (
	"bufio"
	"compress/gzip"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/collation"
)

// The root FractionalUCA gives passes CLDR's conformance tests for its
// release (common/uca/CollationTest_CLDR_*_SHORT.txt, vendored gzipped in
// internal/collation/testdata): every line sorts at or after the line
// before it, at the identical level, with variable characters
// non-ignorable in one file and shifted in the other. Lines with lone
// surrogates, which a Nomi string cannot hold, are skipped.
func TestRootConformanceNonIgnorable(t *testing.T) {
	conformance(t, "CollationTest_CLDR_NON_IGNORABLE_SHORT.txt.gz", false)
}

func TestRootConformanceShifted(t *testing.T) {
	conformance(t, "CollationTest_CLDR_SHIFTED_SHORT.txt.gz", true)
}

func conformance(t *testing.T, file string, shifted bool) {
	fu, err := os.Open(filepath.Join("..", "..", "cldrgen", "data", "collation", "FractionalUCA_SHORT.txt"))
	if err != nil {
		t.Fatal(err)
	}
	defer fu.Close()
	fr, err := ReadFractional(fu)
	if err != nil {
		t.Fatal(err)
	}
	f, err := os.Open(filepath.Join("..", "testdata", file))
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	z, err := gzip.NewReader(f)
	if err != nil {
		t.Fatal(err)
	}
	c := collation.New(fr.Root(), nil, func(s *collation.Settings) {
		s.Strength = collation.Identical
		s.Shifted = shifted
	})
	sc := bufio.NewScanner(z)
	var prev, prevLine string
	lines, failed, surrogates, n := 0, 0, 0, 0
	for sc.Scan() {
		n++
		line := sc.Text()
		if i := strings.Index(line, "#"); i >= 0 {
			line = line[:i]
		}
		if line = strings.TrimSpace(line); line == "" {
			continue
		}
		var b strings.Builder
		sur := false
		for _, h := range strings.Fields(line) {
			v, err := strconv.ParseUint(h, 16, 32)
			if err != nil {
				t.Fatalf("line %d: %v", n, err)
			}
			if v >= 0xd800 && v <= 0xdfff {
				sur = true
			}
			b.WriteRune(rune(v))
		}
		if sur {
			surrogates++
			continue
		}
		s := b.String()
		lines++
		if lines > 1 && c.Compare(prev, s) > 0 {
			failed++
			if failed <= 20 {
				t.Errorf("line %d: %s sorts after the next line %s", n, prevLine, line)
			}
		}
		prev, prevLine = s, line
	}
	if err := sc.Err(); err != nil {
		t.Fatal(err)
	}
	t.Logf("%s: %d of %d lines in order (%d lines with lone surrogates skipped)", file, lines-failed, lines, surrogates)
}
