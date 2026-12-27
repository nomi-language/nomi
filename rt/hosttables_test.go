package rt

import (
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"maps"
	"os"
	"path/filepath"
	"reflect"
	"runtime"
	"slices"
	"strconv"
	"strings"
	"testing"
	"unicode"
	"unicode/utf8"

	"github.com/rivo/uniseg"
	"golang.org/x/text/unicode/norm"
)

// TestHostTables writes the Unicode tables of the Rust engine's host
// functions (rust/nomi-host/src/tables.rs) to the file NOMI_HOST_TABLES
// names, an absolute path. Without the variable it is skipped.
//
// As with TestTextTables, a table holds what this package's own sources
// answer for each code point: the case mappings of Go's unicode package, the
// segmentation properties of uniseg and the normalization data of x/text.
// uniseg exports none of its properties, so they are read from its source.
// Regenerate the file after a new Go toolchain, uniseg or x/text.
func TestHostTables(t *testing.T) {
	path := os.Getenv("NOMI_HOST_TABLES")
	if path == "" {
		t.Skip("writes the Rust host functions' tables; set NOMI_HOST_TABLES to the file to write")
	}
	var b strings.Builder
	fmt.Fprintf(&b, `//! Unicode tables, written by TestHostTables (rt/hosttables_test.go). Do not
//! edit: docs/contributing/harnesses.md ("The Rust engine") says how to write
//! them again.
//!
//! The case mappings are Go's unicode package's: %s, Unicode %s.
//! The word, sentence and line break properties and the widths are
//! github.com/rivo/uniseg %s's, Unicode 15.0.0. The normalization data is
//! golang.org/x/text's, Unicode %s.
//!
//! Each table is sorted, and a range holds its last code point.

use crate::normalize::Info;
use crate::segment::{Line, Sentence, Word};
use crate::width::Cells;
`, runtime.Version(), unicode.Version, unisegVersion(t), norm.Version)

	writeCaseTable(&b, "UPPERCASE", "upper", unicode.ToUpper)
	writeCaseTable(&b, "LOWERCASE", "lower", unicode.ToLower)
	writeSegmentTables(t, &b)
	writeNormTables(t, &b)
	if err := os.WriteFile(path, []byte(b.String()), 0o644); err != nil {
		t.Fatal(err)
	}
}

// writeClassTable writes the runs of code points class answers alike for,
// each with that answer as a value of the Rust type typ.
func writeClassTable(b *strings.Builder, name, typ, doc string, class func(rune) string) {
	var cells []string
	for _, r := range scalarRanges(class) {
		cells = append(cells, fmt.Sprintf("(%#x, %#x, %s)", r.lo, r.hi, r.class))
	}
	writeRustTable(b, name, "(u32, u32, "+typ+")", doc, cells)
}

// writeCaseTable writes the code points to maps, as runs of one distance to
// what they map to. A run steps by 1, or by 2 where the letters of the two
// cases alternate.
func writeCaseTable(b *strings.Builder, name, which string, to func(rune) rune) {
	type run struct{ lo, hi, step, delta rune }
	var runs []run
	for r := rune(0); r <= unicode.MaxRune; r++ {
		delta := to(r) - r
		if delta == 0 {
			continue
		}
		if n := len(runs); n > 0 && runs[n-1].delta == delta {
			last := &runs[n-1]
			step := r - last.hi
			if step <= 2 && (last.lo == last.hi || last.step == step) {
				last.hi, last.step = r, step
				continue
			}
		}
		runs = append(runs, run{r, r, 1, delta})
	}
	var cells []string
	for _, r := range runs {
		cells = append(cells, fmt.Sprintf("(%#x, %#x, (%d, %d))", r.lo, r.hi, r.step, r.delta))
	}
	writeRustTable(b, name, "(u32, u32, (u32, i32))",
		"The code points with another "+which+" case: each run's step, and the distance\n/// to that case.", cells)
}

// unisegTable reads one of uniseg's property tables from its source: the
// names of the constants each code point has. Some rows overlap, so a code
// point has what uniseg's binary search over the rows finds for it.
func unisegTable(t *testing.T, name string) map[rune][]string {
	file, _ := runtime.FuncForPC(reflect.ValueOf(uniseg.StringWidth).Pointer()).FileLine(0)
	paths, err := filepath.Glob(filepath.Join(filepath.Dir(file), "*.go"))
	if err != nil {
		t.Fatal(err)
	}
	type row struct {
		lo, hi rune
		names  []string
	}
	var rows []row
	for _, path := range paths {
		if strings.HasSuffix(path, "_test.go") {
			continue
		}
		f, err := parser.ParseFile(token.NewFileSet(), path, nil, 0)
		if err != nil {
			t.Fatal(err)
		}
		object := f.Scope.Lookup(name)
		if object == nil {
			continue
		}
		for _, elt := range object.Decl.(*ast.ValueSpec).Values[0].(*ast.CompositeLit).Elts {
			var bounds []rune
			var names []string
			for _, cell := range elt.(*ast.CompositeLit).Elts {
				switch cell := cell.(type) {
				case *ast.BasicLit:
					n, err := strconv.ParseInt(cell.Value, 0, 32)
					if err != nil {
						t.Fatal(err)
					}
					bounds = append(bounds, rune(n))
				case *ast.Ident:
					names = append(names, cell.Name)
				}
			}
			rows = append(rows, row{bounds[0], bounds[1], names})
		}
	}
	if len(rows) == 0 {
		t.Fatalf("uniseg's source, looked for beside %s, has no table %s", file, name)
	}
	table := map[rune][]string{}
	for r := rune(0); r <= unicode.MaxRune; r++ {
		// Written out, since sort.Search would look at other rows.
		for from, to := 0, len(rows); from < to; {
			middle := (from + to) / 2
			switch at := rows[middle]; {
			case r < at.lo:
				to = middle
			case r > at.hi:
				from = middle + 1
			default:
				table[r] = at.names
				from = to
			}
		}
	}
	return table
}

// breakName is the Rust variant for a property constant of uniseg: prCR is
// Cr. Extend and Format are one, since every rule treats them alike.
func breakName(name string) string {
	name = strings.TrimPrefix(name, "pr")
	switch {
	case name == "Format":
		return "Extend"
	case len(name) <= 3:
		return name[:1] + strings.ToLower(name[1:])
	}
	return name
}

func writeSegmentTables(t *testing.T, b *strings.Builder) {
	for _, c := range []struct{ name, typ, doc, table string }{
		{"WORD", "Word", "The word break property of each code point that has one.", "workBreakCodePoints"},
		{"SENTENCE", "Sentence", "The sentence break property of each code point that has one.", "sentenceBreakCodePoints"},
	} {
		table := unisegTable(t, c.table)
		writeClassTable(b, c.name, c.typ, c.doc, func(r rune) string {
			if names := table[r]; names != nil {
				return c.typ + "::" + breakName(names[0])
			}
			return ""
		})
	}

	line := unisegTable(t, "lineBreakCodePoints")
	writeClassTable(b, "LINE", "Line",
		"The line break class of each code point after rule LB1, without those of\n/// class AL.",
		func(r rune) string {
			class, category := "prXX", ""
			if names := line[r]; names != nil {
				class, category = names[0], names[1]
			}
			switch class {
			case "prAL", "prAI", "prSG", "prXX":
				return ""
			case "prSA":
				if category != "gcMn" && category != "gcMc" {
					return ""
				}
				class = "prCM"
			case "prCJ":
				class = "prNS"
			}
			return "Line::" + breakName(class)
		})
	props := graphemePropNames(t)
	prop := func(r rune) string { return props[graphemePropState(r)] }
	writeClassTable(b, "EMOJI_UNASSIGNED", "()",
		"The pictographs that are not assigned.",
		func(r rune) string {
			if names := line[r]; names != nil && names[1] == "gcCn" && prop(r) == "ExtendedPictographic" {
				return "()"
			}
			return ""
		})
	east := unisegTable(t, "eastAsianWidth")
	writeClassTable(b, "EAST_ASIAN", "()",
		"The code points of East Asian width F, W or H.",
		func(r rune) string {
			if names := east[r]; names != nil && (names[0] == "prF" || names[0] == "prW" || names[0] == "prH") {
				return "()"
			}
			return ""
		})
	writeClassTable(b, "CELLS", "Cells",
		"The terminal cells of each code point that does not simply add one.",
		func(r rune) string {
			width := uniseg.StringWidth(string(r))
			switch prop(r) {
			case "ExtendedPictographic":
				return fmt.Sprintf("Cells::Emoji(%d)", width)
			case "RegionalIndicator", "L":
				return fmt.Sprintf("Cells::Whole(%d)", width)
			}
			if width == 1 {
				return ""
			}
			return fmt.Sprintf("Cells::Adds(%d)", width)
		})
}

// normInfo is what normalization knows of one code point. x/text exports the
// combining class but not the counts of non-starters nor whether the code
// point combines with one before it, so all are read from its fields. The
// class is x/text's index of it, which orders as the classes do.
func normInfo(p norm.Properties) (ccc, leading, trailing uint64, back bool) {
	v := reflect.ValueOf(p)
	flags := v.FieldByName("flags").Uint()
	return v.FieldByName("ccc").Uint(), v.FieldByName("nLead").Uint(), flags & 3, flags&8 != 0
}

func writeNormTables(t *testing.T, b *strings.Builder) {
	canonical := func(r rune) norm.Properties { return norm.NFC.PropertiesString(string(r)) }
	compatible := func(r rune) norm.Properties { return norm.NFKC.PropertiesString(string(r)) }

	writeClassTable(b, "INFO", "Info",
		"Each code point with no canonical decomposition that normalization treats\n/// as more than a starter that combines with nothing.",
		func(r rune) string {
			p := canonical(r)
			if p.Decomposition() != nil {
				return ""
			}
			if compatible(r).Decomposition() == nil && compatible(r) != p {
				t.Fatalf("U+%04X differs between NFC and NFKC without a decomposition", r)
			}
			ccc, leading, trailing, back := normInfo(p)
			if ccc == 0 && leading == 0 && trailing == 0 && !back {
				return ""
			}
			return fmt.Sprintf("Info(%d, %d, %d, %t)", ccc, leading, trailing, back)
		})

	var decomposed, wider, pairs []string
	composed := map[uint32]rune{}
	for r := rune(0); r <= unicode.MaxRune; r++ {
		if !utf8.ValidRune(r) {
			continue
		}
		cell := func(p norm.Properties) string {
			_, leading, trailing, _ := normInfo(p)
			return fmt.Sprintf("(%#x, %d, %d, %s)", r, leading, trailing, rustString(string(p.Decomposition())))
		}
		own, compat := canonical(r).Decomposition(), compatible(r).Decomposition()
		if own != nil {
			decomposed = append(decomposed, cell(canonical(r)))
		}
		if string(own) != string(compat) {
			wider = append(wider, cell(compatible(r)))
		}
		// A code point NFC keeps is what its decomposition composes to: the
		// last mark with what the rest composes to.
		if own != nil && norm.NFC.String(string(r)) == string(r) {
			second, size := utf8.DecodeLastRune(own)
			first := []rune(norm.NFC.String(string(own[:len(own)-size])))
			if len(first) != 1 || norm.NFC.String(string([]rune{first[0], second})) != string(r) {
				t.Fatalf("U+%04X is not composed of two code points", r)
			}
			key := uint32(first[0])<<16 | uint32(second)&0xffff
			if composed[key] != 0 {
				t.Fatalf("U+%04X and U+%04X compose from one key", composed[key], r)
			}
			composed[key] = r
		}
	}
	const cell = "(u32, u8, u8, &str)"
	writeRustTable(b, "CANONICAL", cell,
		"Each canonical decomposition but Hangul's: its code point, how many\n/// non-starters it starts and ends with, and the whole decomposition.", decomposed)
	writeRustTable(b, "COMPATIBILITY", cell,
		"The compatibility decompositions that differ from the canonical ones.", wider)
	for _, key := range slices.Sorted(maps.Keys(composed)) {
		pairs = append(pairs, fmt.Sprintf("(%#x, %#x)", key, composed[key]))
	}
	writeRustTable(b, "COMPOSED", "(u32, u32)",
		"The pairs that compose, but Hangul's, and what each composes to. A pair is\n/// the low 16 bits of its first code point, then those of its second.", pairs)
}

func rustString(s string) string {
	var b strings.Builder
	b.WriteByte('"')
	for _, r := range s {
		if r > ' ' && r < 0x7f && r != '"' && r != '\\' {
			b.WriteRune(r)
		} else {
			fmt.Fprintf(&b, "\\u{%x}", r)
		}
	}
	b.WriteByte('"')
	return b.String()
}
