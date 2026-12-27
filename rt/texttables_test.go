package rt

import (
	"fmt"
	"os"
	"runtime"
	"runtime/debug"
	"strings"
	"testing"
	"unicode"
	"unicode/utf8"

	"github.com/rivo/uniseg"
)

// TestTextTables writes the Unicode tables of the Rust engine's text crate
// (rust/nomi-text/src/tables.rs) to the file NOMI_TEXT_TABLES names, an
// absolute path. Without the variable it is skipped.
//
// The Rust crate must answer as this package does, so its tables are what
// this package's own sources answer for each code point: the unicode package
// of the Go toolchain running the test, and uniseg's grapheme cluster
// properties. The two are of different Unicode versions, and the file's
// header names both. Regenerate the file after a new Go toolchain or a new
// uniseg.
func TestTextTables(t *testing.T) {
	path := os.Getenv("NOMI_TEXT_TABLES")
	if path == "" {
		t.Skip("writes the Rust text crate's tables; set NOMI_TEXT_TABLES to the file to write")
	}
	var b strings.Builder
	fmt.Fprintf(&b, `//! Unicode tables, written by TestTextTables (rt/texttables_test.go). Do not
//! edit: docs/contributing/harnesses.md ("The Rust engine") says how to write
//! them again.
//!
//! The categories are Go's unicode package's: %s, Unicode %s.
//! The grapheme cluster properties are github.com/rivo/uniseg %s's,
//! Unicode 15.0.0.
//!
//! Each table is sorted, and a range holds its last code point.

use crate::grapheme::Prop;
`, runtime.Version(), unicode.Version, unisegVersion(t))

	for _, c := range []struct {
		name, doc string
		is        func(rune) bool
	}{
		{"LETTER", "General category L.", unicode.IsLetter},
		{"UPPER", "General category Lu.", unicode.IsUpper},
		{"LOWER", "General category Ll.", unicode.IsLower},
		{"TITLE", "General category Lt.", unicode.IsTitle},
		{"MARK", "General category M.", unicode.IsMark},
		{"NUMBER", "General category N.", unicode.IsNumber},
		{"DECIMAL_DIGIT", "General category Nd.", unicode.IsDigit},
		{"PUNCTUATION", "General category P.", unicode.IsPunct},
		{"SYMBOL", "General category S.", unicode.IsSymbol},
		{"SYMBOL_OTHER", "General category So.", func(r rune) bool { return unicode.Is(unicode.So, r) }},
		{"SEPARATOR", "General category Z.", func(r rune) bool { return unicode.Is(unicode.Z, r) }},
		{"CONTROL", "General category Cc.", unicode.IsControl},
		{"WHITE_SPACE", "The White_Space property.", unicode.IsSpace},
		{"PRINT", "What Go's unicode.IsPrint accepts: categories L, M, N, P and S, and the\n/// ASCII space.", unicode.IsPrint},
	} {
		ranges := scalarRanges(func(r rune) string {
			if c.is(r) {
				return "in"
			}
			return ""
		})
		cells := make([]string, len(ranges))
		for i, r := range ranges {
			cells[i] = fmt.Sprintf("(%#x, %#x)", r.lo, r.hi)
		}
		writeRustTable(&b, c.name, "(u32, u32)", c.doc, cells)
	}

	names := graphemePropNames(t)
	ranges := scalarRanges(func(r rune) string {
		name, ok := names[graphemePropState(r)]
		if !ok {
			t.Fatalf("U+%04X has a grapheme property no sample names", r)
		}
		return name
	})
	cells := make([]string, len(ranges))
	for i, r := range ranges {
		cells[i] = fmt.Sprintf("(%#x, %#x, Prop::%s)", r.lo, r.hi, r.class)
	}
	writeRustTable(&b, "GRAPHEME", "(u32, u32, Prop)",
		"The grapheme cluster property of each code point that has one.", cells)

	if err := os.WriteFile(path, []byte(b.String()), 0o644); err != nil {
		t.Fatal(err)
	}
}

// unisegVersion is the version of uniseg this test was built with.
func unisegVersion(t *testing.T) string {
	info, ok := debug.ReadBuildInfo()
	if !ok {
		t.Fatal("the test binary has no build information")
	}
	for _, m := range info.Deps {
		if m.Path == "github.com/rivo/uniseg" {
			return m.Version
		}
	}
	t.Fatal("the test binary's build information names no uniseg")
	return ""
}

// graphemePropState is the segmenter state uniseg returns after a string of r
// alone. It holds nothing but r's grapheme cluster property, which uniseg
// exports no other way.
func graphemePropState(r rune) int {
	_, _, _, state := uniseg.FirstGraphemeClusterInString(string(r), -1)
	return state
}

// graphemePropNames maps the state of each grapheme cluster property to the
// property's name in Rust, by a code point known to have it. No property maps
// to "", and uniseg has two states for it whose transitions are the same.
func graphemePropNames(t *testing.T) map[int]string {
	names := map[int]string{}
	for _, s := range []struct {
		r    rune
		name string
	}{
		{'a', ""},  // ASCII, which uniseg answers for without its table
		{0xA0, ""}, // in no range of the table
		{'\r', "Cr"},
		{'\n', "Lf"},
		{0, "Control"},
		{0x0300, "Extend"},
		{0x200D, "Zwj"},
		{0x0600, "Prepend"},
		{0x0903, "SpacingMark"},
		{0x1100, "L"},
		{0x1160, "V"},
		{0x11A8, "T"},
		{0xAC00, "Lv"},
		{0xAC01, "Lvt"},
		{0x1F1E6, "RegionalIndicator"},
		{0x1F600, "ExtendedPictographic"},
	} {
		state := graphemePropState(s.r)
		if other, taken := names[state]; taken {
			t.Fatalf("U+%04X has the property of %q, want %q", s.r, other, s.name)
		}
		names[state] = s.name
	}
	return names
}

type classRange struct {
	lo, hi rune
	class  string
}

// scalarRanges is the runs of code points class answers alike for, without
// those it answers "" for. A surrogate is in no run: no string holds one.
func scalarRanges(class func(rune) string) []classRange {
	var out []classRange
	for r := rune(0); r <= unicode.MaxRune; r++ {
		if !utf8.ValidRune(r) {
			continue
		}
		c := class(r)
		if c == "" {
			continue
		}
		if n := len(out); n > 0 && out[n-1].hi == r-1 && out[n-1].class == c {
			out[n-1].hi = r
			continue
		}
		out = append(out, classRange{r, r, c})
	}
	return out
}

// writeRustTable writes a table with as many cells to a line as fit in 100
// columns.
func writeRustTable(b *strings.Builder, name, cell, doc string, cells []string) {
	fmt.Fprintf(b, "\n/// %s\npub(crate) static %s: &[%s] = &[", doc, name, cell)
	width := 101
	for _, c := range cells {
		if width+len(c)+2 > 100 {
			b.WriteString("\n   ")
			width = 3
		}
		b.WriteString(" " + c + ",")
		width += len(c) + 2
	}
	b.WriteString("\n];\n")
}
