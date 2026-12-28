package stdlocale_test

import (
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"maps"
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"slices"
	"strconv"
	"strings"
	"testing"
	"unicode"
	"unicode/utf8"

	"golang.org/x/text/language"
	"golang.org/x/text/unicode/norm"
)

// TestLocaleTables writes the tables of the Rust engine's locale crate
// (rust/nomi-locale/src/tables.rs) to the file NOMI_LOCALE_TABLES names, an
// absolute path. Without the variable it is skipped.
//
// The crate is a port of the parts of golang.org/x/text/language this
// package calls, and keeps that module's numbering of languages, scripts and
// regions, so its tables are that module's own. They are unexported, so the
// test reads them from the source of the version this module requires. The
// tables of decomposition are its unicode/norm's answers. Write the file again
// after a new version.
func TestLocaleTables(t *testing.T) {
	path := os.Getenv("NOMI_LOCALE_TABLES")
	if path == "" {
		t.Skip("writes the Rust locale crate's tables; set NOMI_LOCALE_TABLES to the file to write")
	}
	x := readTextTables(t)
	b := &rustTables{t: t}
	fmt.Fprintf(b, `//! Tables of language tags and of canonical decomposition, written by TestLocaleTables
//! (internal/stdlocale/localetables_test.go). Do not edit:
//! docs/contributing/harnesses.md ("The Rust engine") says how to write them
//! again.
//!
//! They are golang.org/x/text %s's, of CLDR %s and Unicode %s. A
//! language, a script
//! and a region are numbers: a script's is its index in SCRIPT, a region's its
//! index in REGION and REGION_OFFSET, and a language's its index in LANG or,
//! from LANG_OFFSET, its three letters read as a number in base 26. 0 is none
//! of them.

use crate::tag::Alias;

`, x.version, language.CLDRVersion, norm.Version)

	in, match := x.language, x.match
	for _, c := range []struct {
		name string
		from any
	}{
		{"LANG_UND", in["nonCanonicalUnd"]},
		{"LANG_OFFSET", in["langNoIndexOffset"]},
		{"REGION_OFFSET", in["isoRegionOffset"]},
		{"REGION_GROUPS", in["nRegionGroups"]},
		{"EN", match["_en"]},
		{"MO", match["_mo"]},
		{"SH", match["_sh"]},
		{"MD", match["_MD"]},
		{"LATN", match["_Latn"]},
		{"QAAI", match["_Qaai"]},
		{"ZINH", match["_Zinh"]},
		{"ZZZZ", match["_Zzzz"]},
	} {
		fmt.Fprintf(b, "pub(crate) const %s: u16 = %d;\n", c.name, c.from.(uint64))
	}

	b.codes("LANG", "Languages, each with the rest of its ISO 639-3 code: two letters and a byte\n/// that is 0 for a code of three letters.", in["lang"])
	b.ints("LANG_NO_INDEX", "u8", "A bit for each three-letter language that LANG does not hold.", in["langNoIndex"])
	altIDs := in["altLangIndex"].([]any)
	var alt []string
	for _, code := range fourByteCodes(in["altLangISO3"]) {
		if code != "---\x00" && code[0] != 0xff {
			alt = append(alt, fmt.Sprintf("(*b%q, %#x)", code[:3], altIDs[code[3]]))
		}
	}
	b.table("LANG_ALT", "([u8; 3], u16)", "ISO 639-3 codes that LANG's bytes cannot spell.", alt)
	kinds := in["AliasTypes"].([]any)
	var aliases []string
	for i, a := range in["AliasMap"].([]any) {
		kind := []string{"Deprecated", "Macro", "Legacy"}[number(kinds[i])]
		aliases = append(aliases, fmt.Sprintf("(%#x, %#x, Alias::%s)", field(a, "From"), field(a, "To"), kind))
	}
	b.table("LANG_ALIAS", "(u16, u16, Alias)", "Languages with the one that replaces each.", aliases)
	b.ints("SUPPRESS_SCRIPT", "u8", "The script a language of LANG is written in unless a tag says otherwise.", in["suppressScript"])
	b.codes("SCRIPT", "Scripts.", in["script"])

	b.codes("REGION", "Regions, each with the rest of its ISO 3166-1 alpha-3 code.", in["regionISO"])
	altRegions, regionIDs := in["altRegionISO3"].(string), in["altRegionIDs"].([]any)
	var regions []string
	for i, id := range regionIDs {
		regions = append(regions, fmt.Sprintf("(*b%q, %#x)", altRegions[3*i:3*i+3], id))
	}
	b.table("REGION_ALT", "([u8; 3], u16)", "Alpha-3 codes that REGION's bytes cannot spell.", regions)
	b.rows("REGION_ALIAS", "Deprecated regions with the one that replaces each.", in["regionOldMap"], "u16 From", "u16 To")
	groups := number(in["isoRegionOffset"])
	b.ints("GROUP_M49", "u16", "The UN M.49 code of each region below REGION_OFFSET.", in["m49"].([]any)[:groups])
	b.ints("M49_INDEX", "u16", "Where the codes of each 128 begin in FROM_M49.", in["m49Index"])
	b.ints("FROM_M49", "u16", "The low 7 bits of an M.49 code, and its region in the 9 bits below them.", in["fromM49"])
	b.ints("REGION_INCLUSION", "u8", "The set of groups each region is in: an index in REGION_INCLUSION_BITS.", in["regionInclusion"])
	b.ints("REGION_INCLUSION_BITS", "u64", "Sets of groups.", in["regionInclusionBits"])
	b.ints("REGION_CONTAINMENT", "u64", "The groups each group contains.", in["regionContainment"])

	variants := in["variantIndex"].(map[string]any)
	var names []string
	for _, name := range slices.Sorted(maps.Keys(variants)) {
		names = append(names, fmt.Sprintf("(%q, %d)", name, variants[name]))
	}
	b.table("VARIANT", "(&str, u8)", "Variants, each with its place in a tag that has several.", names)
	var whole []string
	for _, tag := range slices.Sorted(maps.Keys(in["grandfatheredMap"].(map[string]any))) {
		is, err := language.Raw.Parse(tag)
		if err != nil {
			t.Fatal(err)
		}
		whole = append(whole, fmt.Sprintf("(%q, %q)", tag, is))
	}
	b.table("GRANDFATHERED", "(&str, &str)", "Whole tags that are read as another.", whole)

	b.rows("LIKELY_LANG", "The likely region and script of each language of LANG, and flags. With\n/// IS_LIST they are a start and a count in LIKELY_LANG_LIST.", in["likelyLang"], "u16 region", "u16 script", "u8 flags")
	b.rows("LIKELY_LANG_LIST", "Lists for LIKELY_LANG.", in["likelyLangList"], "u16 region", "u16 script", "u8 flags")
	b.rows("LIKELY_SCRIPT", "The likely language and region of each script.", in["likelyScript"], "u16 lang", "u16 region")
	b.rows("LIKELY_REGION", "The likely language and script of each region, and flags. With IS_LIST\n/// they are a start and a count in LIKELY_REGION_LIST.", in["likelyRegion"], "u16 lang", "u16 script", "u8 flags")
	b.rows("LIKELY_REGION_LIST", "Lists for LIKELY_REGION.", in["likelyRegionList"], "u16 lang", "u16 script", "u8 flags")
	b.rows("LIKELY_REGION_GROUP", "The likely language, region and script of each group of regions.", in["likelyRegionGroup"], "u16 lang", "u16 region", "u16 script")

	b.ints("COMPACT", "u32", "The tags x/text has a number for: language, script and region in 12, 8 and\n/// 12 bits. An `rg` extension is rewritten in these alone.", x.compact["coreTags"])
	var special []string
	for _, tag := range strings.Split(x.compact["specialTagsStr"].(string), " ") {
		special = append(special, strconv.Quote(tag))
	}
	b.table("COMPACT_SPECIAL", "&str", "The tags of COMPACT with a variant or an extension.", special)

	b.ints("MATCH_GROUPS", "u8", "The sets of regions MATCH_REGION speaks of that each region is in.", match["regionToGroups"].([]any)[:len(in["regionInclusion"].([]any))])
	b.rows("MATCH_LANG", "Languages whose readers can read another: wanted, had, the distance, and\n/// whether it holds in that direction alone.", match["matchLang"], "u16 want", "u16 have", "u8 distance", "bool oneway")
	b.rows("MATCH_SCRIPT", "Scripts whose readers can read another: the languages and then the scripts\n/// wanted and had.", match["matchScript"], "u16 wantLang", "u16 haveLang", "u16 wantScript", "u16 haveScript")
	b.rows("MATCH_REGION", "The distance of two regions in a language: its script or 0, a set of\n/// MATCH_GROUPS (0x80 for outside it), and the distance.", match["matchRegion"], "u16 lang", "u16 script", "u8 group", "u8 distance")
	var paradigms []string
	for _, p := range match["paradigmLocales"].([]any) {
		p := p.([]any)
		paradigms = append(paradigms, fmt.Sprintf("(%#x, %#x, %#x)", p[0], number(p[1]), p[2]))
	}
	b.table("PARADIGM", "(u16, u16, u16)", "A language with two regions it is preferred in; 0 is its likely one.", paradigms)
	b.decompositions()

	if err := os.WriteFile(path, []byte(b.String()), 0o644); err != nil {
		t.Fatal(err)
	}
}

// decompositions writes what NFD, which text is compared in, knows of each
// code point. norm.Properties does not export the counts of non-starters.
func (b *rustTables) decompositions() {
	var marks, decomposed []string
	var first, last rune
	var of string
	flush := func() {
		if of != "" {
			marks = append(marks, fmt.Sprintf("(%#x, %#x, %s)", first, last, of))
		}
	}
	for r := rune(0); r <= unicode.MaxRune; r++ {
		if !utf8.ValidRune(r) {
			continue
		}
		p := norm.NFD.PropertiesString(string(r))
		fields := reflect.ValueOf(p)
		leading, trailing := fields.FieldByName("nLead").Uint(), fields.FieldByName("flags").Uint()&3
		mark := ""
		if d := p.Decomposition(); d != nil {
			var text strings.Builder
			for _, c := range string(d) {
				fmt.Fprintf(&text, `\u{%x}`, c)
			}
			decomposed = append(decomposed, fmt.Sprintf(`(%#x, %d, %d, "%s")`, r, leading, trailing, text.String()))
		} else if p.CCC() != 0 || leading != 0 || trailing != 0 {
			mark = fmt.Sprintf("(%d, %d, %d)", p.CCC(), leading, trailing)
		}
		if mark == of && r == last+1 {
			last = r
			continue
		}
		flush()
		first, last, of = r, r, mark
	}
	flush()
	b.table("MARKS", "(u32, u32, (u8, u8, u8))", "Ranges of code points with no decomposition that are not plain starters: the\n/// combining class, and how many non-starters each starts and ends with.", marks)
	b.table("DECOMPOSED", "(u32, u8, u8, &str)", "Each canonical decomposition but Hangul's, whole, after how many\n/// non-starters it starts and ends with.", decomposed)
}

// rustTables is a Rust source of static tables.
type rustTables struct {
	strings.Builder
	t *testing.T
}

// table writes a table with as many cells to a line as fit in 100 columns.
func (b *rustTables) table(name, cell, doc string, cells []string) {
	if len(cells) == 0 {
		b.t.Fatalf("%s is empty", name)
	}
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

func (b *rustTables) ints(name, kind, doc string, list any) {
	var cells []string
	for _, v := range list.([]any) {
		cells = append(cells, fmt.Sprintf("%#x", number(v)))
	}
	b.table(name, kind, doc, cells)
}

// codes writes a tag.Index: a string of codes of four bytes.
func (b *rustTables) codes(name, doc string, index any) {
	var cells []string
	for _, code := range fourByteCodes(index) {
		var text strings.Builder
		for _, c := range []byte(code) {
			if c > ' ' && c < 0x7f {
				text.WriteByte(c)
			} else {
				fmt.Fprintf(&text, `\x%02x`, c)
			}
		}
		cells = append(cells, `*b"`+text.String()+`"`)
	}
	b.table(name, "[u8; 4]", doc, cells)
}

// rows writes a list of structs as tuples of the fields named, each after
// its Rust type.
func (b *rustTables) rows(name, doc string, list any, fields ...string) {
	var types, cells []string
	for _, f := range fields {
		kind, _, _ := strings.Cut(f, " ")
		types = append(types, kind)
	}
	for _, row := range list.([]any) {
		var cell []string
		for _, f := range fields {
			kind, name, _ := strings.Cut(f, " ")
			v := fmt.Sprintf("%#x", field(row, name))
			if kind == "bool" {
				v = strconv.FormatBool(field(row, name) != 0)
			}
			cell = append(cell, v)
		}
		cells = append(cells, "("+strings.Join(cell, ", ")+")")
	}
	b.table(name, "("+strings.Join(types, ", ")+")", doc, cells)
}

func fourByteCodes(index any) []string {
	var out []string
	for code := range slices.Chunk([]byte(index.(string)), 4) {
		out = append(out, string(code))
	}
	return out
}

// field is a field of a struct literal, 0 when it or the whole struct is
// left out.
func field(row any, name string) uint64 {
	if row == nil {
		return 0
	}
	return number(row.(map[string]any)[name])
}

func number(v any) uint64 {
	if v == nil {
		return 0
	}
	return v.(uint64)
}

// textTables are the constants and variables of golang.org/x/text's packages
// of tags whose values are literals, by name: a uint64, a string, a []any
// with nil for an element left out, or a map[string]any for a struct or a
// map. A bool is 0 or 1.
type textTables struct {
	version string
	// language is internal/language, compact its package compact, and match
	// the public language package.
	language, compact, match map[string]any
}

func readTextTables(t *testing.T) textTables {
	t.Helper()
	out, err := exec.Command("go", "list", "-m", "-f", "{{.Version}}\t{{.Dir}}", "golang.org/x/text").Output()
	if err != nil {
		t.Fatalf("go list -m golang.org/x/text: %v", err)
	}
	version, dir, _ := strings.Cut(strings.TrimSpace(string(out)), "\t")
	return textTables{
		version:  version,
		language: literals(t, filepath.Join(dir, "internal/language"), "tables.go", "lookup.go"),
		compact:  literals(t, filepath.Join(dir, "internal/language/compact"), "tables.go"),
		match:    literals(t, filepath.Join(dir, "language"), "tables.go"),
	}
}

// literals reads the package-level declarations of a package's files.
func literals(t *testing.T, dir string, files ...string) map[string]any {
	t.Helper()
	out := map[string]any{}
	for _, name := range files {
		file, err := parser.ParseFile(token.NewFileSet(), filepath.Join(dir, name), nil, 0)
		if err != nil {
			t.Fatal(err)
		}
		for _, d := range file.Decls {
			decl, ok := d.(*ast.GenDecl)
			if !ok {
				continue
			}
			for _, s := range decl.Specs {
				if spec, ok := s.(*ast.ValueSpec); ok {
					for i, value := range spec.Values {
						if v, ok := literal(value); ok {
							out[spec.Names[i].Name] = v
						}
					}
				}
			}
		}
	}
	return out
}

// literal is the value of e, when it is a literal textTables can hold. An
// element that is not one, such as a named constant in a map, is nil.
func literal(e ast.Expr) (any, bool) {
	switch e := e.(type) {
	case *ast.BasicLit:
		switch e.Kind {
		case token.INT:
			n, err := strconv.ParseUint(e.Value, 0, 64)
			return n, err == nil
		case token.STRING:
			s, err := strconv.Unquote(e.Value)
			return s, err == nil
		case token.CHAR:
			c, _, _, err := strconv.UnquoteChar(strings.Trim(e.Value, "'"), '\'')
			return uint64(c), err == nil
		}
	case *ast.Ident:
		return map[string]uint64{"true": 1}[e.Name], e.Name == "true" || e.Name == "false"
	case *ast.BinaryExpr:
		x, _ := literal(e.X)
		y, _ := literal(e.Y)
		a, okA := x.(string)
		b, okB := y.(string)
		return a + b, e.Op == token.ADD && okA && okB
	case *ast.CompositeLit:
		return composite(e), true
	}
	return nil, false
}

// composite is a composite literal: a list when its keys are indexes or it
// has none, else a map by the name of a field or a key's text.
func composite(e *ast.CompositeLit) any {
	named := map[string]any{}
	var list []any
	if array, ok := e.Type.(*ast.ArrayType); ok {
		if n, ok := array.Len.(*ast.BasicLit); ok {
			size, _ := literal(n)
			list = make([]any, size.(uint64))
		}
	}
	at := 0
	for _, elt := range e.Elts {
		value := elt
		if pair, ok := elt.(*ast.KeyValueExpr); ok {
			value = pair.Value
			v, _ := literal(value)
			if field, ok := pair.Key.(*ast.Ident); ok {
				named[field.Name] = v
				continue
			}
			switch key, _ := literal(pair.Key); key := key.(type) {
			case string:
				named[key] = v
				continue
			case []any:
				var text []byte
				for _, c := range key {
					text = append(text, byte(c.(uint64)))
				}
				named[string(text)] = v
				continue
			case uint64:
				at = int(key)
			}
		}
		v, _ := literal(value)
		for len(list) <= at {
			list = append(list, nil)
		}
		list[at] = v
		at++
	}
	if len(named) > 0 {
		return named
	}
	return list
}
