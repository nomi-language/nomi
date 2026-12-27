package rt

import (
	"bufio"
	"encoding/json"
	"fmt"
	"maps"
	"math"
	"math/rand"
	"os"
	"slices"
	"strings"
	"testing"
	"unicode"
	"unicode/utf8"
)

// TestTextExport writes what this package's text functions answer to the
// file NOMI_TEXT_EXPORT names, an absolute path, one JSON object to a line,
// for the Rust engine's text crate to answer the same
// (rust/nomi-text/tests/differential.rs). Without the variable it is
// skipped. The cases are drawn from a fixed seed, so two runs of one
// toolchain write one file.
//
// A text is written as its bytes in base64, since a case may hold a
// surrogate's bytes or a lone byte that JSON cannot carry, and a 64-bit
// number as 16 hexadecimal digits.
func TestTextExport(t *testing.T) {
	exportCases(t, "NOMI_TEXT_EXPORT", "the text functions' answers", func(x *textExporter) {
		x.codepointBlocks()
		x.scalars()
		x.escapes()
		x.propertySequences()
		x.texts()
		x.unquotes()
		x.diffs()
		x.hashes()
		t.Logf("the literal of %d texts panics here", x.panics)
	})
}

// exportCases runs write over an exporter to the file the variable env
// names, and logs how many cases of each kind it wrote. It skips the test
// when env is unset.
func exportCases(t *testing.T, env, what string, write func(x *textExporter)) {
	path := os.Getenv(env)
	if path == "" {
		t.Skipf("writes %s for the Rust engine; set %s to the file to write", what, env)
	}
	f, err := os.Create(path)
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	w := bufio.NewWriter(f)
	x := &textExporter{t: t, enc: json.NewEncoder(w), rnd: rand.New(rand.NewSource(20261227)), counts: map[string]int{}}

	write(x)
	if err := w.Flush(); err != nil {
		t.Fatal(err)
	}
	total := 0
	for _, kind := range slices.Sorted(maps.Keys(x.counts)) {
		t.Logf("%s: %d", kind, x.counts[kind])
		total += x.counts[kind]
	}
	t.Logf("%d cases", total)
}

type textExporter struct {
	t      *testing.T
	enc    *json.Encoder
	rnd    *rand.Rand
	counts map[string]int
	panics int
}

// textCase is one line: its kind and what the kind's fields hold.
type textCase map[string]any

func (x *textExporter) write(kind string, c textCase) {
	c["kind"] = kind
	x.counts[kind]++
	if err := x.enc.Encode(c); err != nil {
		x.t.Fatal(err)
	}
}

func hex64(v uint64) string { return fmt.Sprintf("%016x", v) }

// codepointBlocks writes, for each scalar value, a mask: a bit for each
// classifier, one for whether the literal of the codepoint alone is itself
// in quotes, and one for each probe, a code point before or after which it
// joins a cluster. Together the probes tell every grapheme property apart.
// A block is 256 code points, its masks run-length encoded as value, count
// pairs, and 0 for a surrogate.
func (x *textExporter) codepointBlocks() {
	classes := []func(Codepoint) bool{
		CodepointIsLetter, CodepointIsWhitespace, CodepointIsUpper, CodepointIsLower,
		CodepointIsTitle, CodepointIsMark, CodepointIsNumber, CodepointIsPunctuation,
		CodepointIsSymbol, CodepointIsSeparator, CodepointIsControl,
		func(c Codepoint) bool { return unicode.IsDigit(rune(c)) },
	}
	probes := []func(s string) string{
		func(s string) string { return "a" + s },
		func(s string) string { return s + "a" },
		func(s string) string { return "\r" + s },
		func(s string) string { return s + "\u0300" },
		func(s string) string { return "\u1100" + s },
		func(s string) string { return "\u1160" + s },
		func(s string) string { return "\u11a8" + s },
		func(s string) string { return "\U0001F600\u200d" + s },
		func(s string) string { return "\U0001F600" + s + "\u200d\U0001F600" },
		func(s string) string { return "\U0001F1E6" + s },
	}
	for block := rune(0); block <= unicode.MaxRune; block += 256 {
		var runs []int
		for r := block; r < block+256; r++ {
			mask := 0
			if utf8.ValidRune(r) {
				bit := 0
				set := func(on bool) {
					if on {
						mask |= 1 << bit
					}
					bit++
				}
				for _, is := range classes {
					set(is(Codepoint(r)))
				}
				s := CodepointToString(Codepoint(r))
				set(StringLiteral(s) == `"`+s+`"`)
				for _, probe := range probes {
					set(StringLength(probe(s)) == 1)
				}
			}
			if n := len(runs); n > 0 && runs[n-2] == mask {
				runs[n-1]++
			} else {
				runs = append(runs, mask, 1)
			}
		}
		x.write("block", textCase{"first": block, "runs": runs})
	}
}

// scalars writes Int.to_codepoint at the edges of its domain and past it.
func (x *textExporter) scalars() {
	ns := []int64{math.MinInt64, -1, 0, 1, 0xD7FF, 0xD800, 0xDFFF, 0xE000, 0x10FFFF, 0x110000, 1 << 32, 1<<32 + 65, math.MaxInt64}
	for range 200 {
		ns = append(ns, x.rnd.Int63n(0x120000))
	}
	for _, n := range ns {
		cp := IntToCodepoint(SmallInt(n))
		c := textCase{"n": hex64(uint64(n)), "ok": cp.Tag == TagSome}
		if cp.Tag == TagSome {
			c["text"] = []byte(CodepointToString(cp.Some))
		}
		x.write("scalar", c)
	}
}

func (x *textExporter) escapes() {
	for b := range 256 {
		r, ok := DecodeStringEscape(byte(b))
		x.write("escape", textCase{"byte": b, "ok": ok, "rune": r})
	}
}

// clusterLens is the byte length of each cluster of s.
func clusterLens(s string) []int {
	lens := []int{}
	EachGraphemeCluster(s, func(c string) bool {
		lens = append(lens, len(c))
		return true
	})
	return lens
}

// propertySequences writes the clusters of every sequence of one to four
// code points over one code point of each grapheme property.
func (x *textExporter) propertySequences() {
	alphabet := []string{
		"a", "\r", "\n", "\x01", "\u0300", "\u200d", "\u0600", "\u0903", "\u1100", "\u1160",
		"\u11a8", "\uac00", "\uac01", "\U0001F1E6", "\U0001F600",
	}
	var extend func(prefix string, left int)
	extend = func(prefix string, left int) {
		if left == 0 {
			return
		}
		for _, a := range alphabet {
			s := prefix + a
			x.write("clusters", textCase{"text": []byte(s), "lens": clusterLens(s)})
			extend(s, left-1)
		}
	}
	extend("", 4)
}

// text writes every function of one string: its clusters, codepoints,
// reverse, some slices, and its literal forms. The literal of a string whose
// bytes are not UTF-8 may panic here (joinsScript slices past the end), and
// is then left out.
func (x *textExporter) text(s string) {
	lens := clusterLens(s)
	points := []int64{}
	for c := StringToCodepoints(s); c != nil; c = c.Tail {
		points = append(points, int64(c.Head))
	}
	n := StringLength(s)
	bounds := [][2]int64{{0, n}, {math.MinInt64, 1}, {1, math.MaxInt64}, {2, 1}}
	for range 4 {
		bounds = append(bounds, [2]int64{x.rnd.Int63n(n+5) - 2, x.rnd.Int63n(n+5) - 2})
	}
	sliced := []any{}
	for _, b := range bounds {
		sliced = append(sliced, []any{hex64(uint64(b[0])), hex64(uint64(b[1])),
			[]byte(StringSlice(s, SmallInt(b[0]), SmallInt(b[1])))})
	}
	c := textCase{
		"text": []byte(s), "lens": lens, "points": points, "length": n,
		"reverse": []byte(StringReverse(s)), "slices": sliced,
	}
	func() {
		defer func() {
			if recover() != nil {
				if utf8.ValidString(s) {
					x.t.Errorf("the literal of %q panics", s)
				}
				x.panics++
			}
		}()
		c["literal"], c["body"] = []byte(StringLiteral(s)), []byte(StringLiteralBody(s))
	}()
	x.write("text", c)
}

// textPieces are the units random texts are made of, by what they are for.
var textPieces = [][]string{
	{"a", "Z", "7", " ", "hello", ".", "é", "ß", "漢", "字"},
	{"\n", "\r", "\r\n", "\t", "\\", `"`, "$", "{", "${", "}", `\n`, `\u{41}`},
	{"\x00", "\x01", "\x1b", "\x7f", "\u0085", "\u009f", "\u00a0", "\u00ad", "\u2028", "\u2029", "\ufeff", "\u200b", "\u2060", "\u202f", "\u3000"},
	{"\ue000", "\uf8ff", "\U000F0000", "\U0010FFFD", "\U0010FFFF", "\uffff", "\ufdd0", "\ufffd", "\u0378"},
	{"\u200d", "\u200c", "\ufe0e", "\ufe0f", "\U000E0100", "\u20e3", "1", "#", "1\ufe0f\u20e3", "漢\U000E0100"},
	{"\U0001F44D", "\U0001F3FB", "\U0001F3FF", "\U0001F44D\U0001F3FD", "\U0001F469\u200d\U0001F4BB",
		"\U0001F468\u200d\U0001F469\u200d\U0001F467\u200d\U0001F466", "\u2764\ufe0f", "\u263a\ufe0e",
		"\U0001F469\U0001F3FD\u200d\U0001F680", "\U0001F3F3\ufe0f\u200d\U0001F308", "\u00a9", "\u00ae"},
	{"\U0001F1F5", "\U0001F1F1", "\U0001F1F5\U0001F1F1", "\U0001F1EF\U0001F1F5"},
	{"\U0001F3F4", "\U000E0067", "\U000E0062", "\U000E007F", "\U0001F3F4\U000E0067\U000E0062\U000E0065\U000E006E\U000E0067\U000E007F"},
	{"\u1100", "\u115f", "\u1161", "\u11a8", "\uac00", "\uac01", "\ud7a3", "\ua960", "\ud7b0", "\ud7cb"},
	{"क", "ष", "\u094d", "\u093c", "\u0903", "\u093f", "क\u094dष", "क\u094d\u200dष", "क\u094d\u200cष", "র", "\u09cd", "ন\u0d4d", "അ", "\u0d4d", "\u0d4e", "റ"},
	{"ی", "خ", "م\u200cن", "ه\u200cه", "\u0600", "\u06dd", "\u064e", "ל", "\u05b0"},
	{"e\u0301", "\u0301", "\u0308", "\u0489", "\u0f39", "\u0e33", "\u0eb3", "\U0001D165", "\U000110BD", "\U00011A3A"},
}

// invalidPieces hold bytes that are no part of a UTF-8 sequence.
var invalidPieces = []string{"\xff", "\x80", "\xc0\xaf", "\xe2\x82", "\xed\xa0\x80", "\xf4\x90\x80\x80", "\xf0\x9f\x98", "\xc3", "\xff\u0301", "\xff\u200dab", "\xff\u200d", "\u0600\xff\u200dक"}

func (x *textExporter) pick(from []string) string { return from[x.rnd.Intn(len(from))] }

// mixed is n pieces, each from one of a few sets so that a text's pieces meet
// others of their own kind.
func (x *textExporter) mixed(n int, sets ...[]string) string {
	var b strings.Builder
	for range n {
		b.WriteString(x.pick(sets[x.rnd.Intn(len(sets))]))
	}
	return b.String()
}

func (x *textExporter) texts() {
	x.text("")
	// Texts of each set alone, of two sets, and of all.
	for _, set := range textPieces {
		for range 300 {
			x.text(x.mixed(1+x.rnd.Intn(10), set))
		}
	}
	for range 6000 {
		x.text(x.mixed(1+x.rnd.Intn(16), textPieces[x.rnd.Intn(len(textPieces))], textPieces[x.rnd.Intn(len(textPieces))]))
	}
	for range 3000 {
		x.text(x.mixed(1+x.rnd.Intn(30), textPieces...))
	}
	// Texts of each script's code points, with joiners and marks among them.
	var tables []*unicode.RangeTable
	for _, name := range slices.Sorted(maps.Keys(unicode.Scripts)) {
		table := unicode.Scripts[name]
		tables = append(tables, table)
		for range 20 {
			var b strings.Builder
			for range 2 + x.rnd.Intn(12) {
				b.WriteRune(x.runeOf(table))
				if x.rnd.Intn(5) == 0 {
					b.WriteString(x.pick([]string{"\u200d", "\u200c", "\u0301", " ", "a"}))
				}
			}
			x.text(b.String())
		}
	}
	for range 2000 {
		var b strings.Builder
		for range 1 + x.rnd.Intn(20) {
			b.WriteRune(x.runeOf(tables[x.rnd.Intn(len(tables))]))
		}
		x.text(b.String())
	}
	// Any scalar value, most of them unassigned.
	for range 1000 {
		var b strings.Builder
		for range 1 + x.rnd.Intn(8) {
			if r := rune(x.rnd.Intn(unicode.MaxRune + 1)); utf8.ValidRune(r) {
				b.WriteRune(r)
			}
		}
		x.text(b.String())
	}
	// Bytes that are not UTF-8.
	for range 2000 {
		x.text(x.mixed(1+x.rnd.Intn(8), invalidPieces, textPieces[x.rnd.Intn(len(textPieces))]))
	}
	for range 500 {
		b := make([]byte, 1+x.rnd.Intn(12))
		x.rnd.Read(b)
		x.text(string(b))
	}
	// Texts past the length whose index is kept, ASCII ones among them.
	for range 150 {
		x.text(x.mixed(200+x.rnd.Intn(1500), textPieces...))
	}
	for range 30 {
		x.text(strings.Repeat(x.mixed(3, textPieces[0][:7]), 100+x.rnd.Intn(500)))
		x.text(strings.Repeat("\U0001F1EB", 77+x.rnd.Intn(300)) + "x")
	}
}

func (x *textExporter) runeOf(table *unicode.RangeTable) rune {
	i := x.rnd.Intn(len(table.R16) + len(table.R32))
	if i < len(table.R16) {
		r := table.R16[i]
		return rune(int(r.Lo) + x.rnd.Intn(int(r.Hi-r.Lo)/int(r.Stride)+1)*int(r.Stride))
	}
	r := table.R32[i-len(table.R16)]
	return rune(int(r.Lo) + x.rnd.Intn(int(r.Hi-r.Lo)/int(r.Stride)+1)*int(r.Stride))
}

// unquotes writes UnquoteStringLiteral of literals, of literals with a byte
// changed, and of texts made of escapes and parts of them.
func (x *textExporter) unquotes() {
	parts := []string{`"`, `\`, `\n`, `\"`, `\\`, `\t`, `\r`, `\$`, `\${`, `${`, `\u`, `\u{`, `\u{}`, `}`, `\u{41}`, `\u{0041}`,
		`\u{1F600}`, `\u{1f600}`, `\u{0000041}`, `\u{d800}`, `\u{DFFF}`, `\u{110000}`, `\u{10ffff}`, `\u{+1}`, `\u{4_1}`, `\u{ 41}`, `\u{xyz}`,
		`\q`, `\0`, "a", "é", "\xff", "\n", "{", "👩"}
	unquote := func(text string) {
		s, ok := UnquoteStringLiteral(text)
		x.write("unquote", textCase{"text": []byte(text), "ok": ok, "out": []byte(s)})
	}
	unquote("")
	for _, p := range parts {
		unquote(p)
		unquote(`"` + p + `"`)
	}
	for range 3000 {
		unquote(`"` + x.mixed(x.rnd.Intn(6), parts) + `"`)
	}
	for range 2000 {
		lit := StringLiteral(x.mixed(x.rnd.Intn(8), textPieces...))
		unquote(lit)
		b := []byte(lit)
		b[x.rnd.Intn(len(b))] = x.pick([]string{`"`, `\`, "{", "}", "u", "a", "\x80"})[0]
		unquote(string(b))
	}
}

func (x *textExporter) diff(d *AssertionStringDiff) {
	plain, color := &strings.Builder{}, &strings.Builder{}
	assertionReportStyle{label: undecorated, del: undecorated, ins: undecorated}.writeStringDiff(plain, "  ", d)
	assertionReportStyle{label: Dim, del: diffRed, ins: Green}.writeStringDiff(color, "", d)
	x.write("diff", textCase{
		"actual_expr": []byte(d.ActualExpr), "actual": []byte(d.Actual),
		"expected_expr": []byte(d.ExpectedExpr), "expected": []byte(d.Expected),
		"expected_line": d.ExpectedLine, "header": []byte(d.Header),
		"shown":  StringDiff(d.ActualExpr, d.Actual, d.ExpectedExpr, d.Expected) != nil,
		"elided": []byte(d.ElidedLiteral()),
		"plain":  []byte(plain.String()), "color": []byte(color.String()),
	})
}

func (x *textExporter) diffs() {
	x.t.Setenv("NOMI_COLOR", "always")
	exprs := []string{"", "run.output", "actual", "\"\"\"\n    a\n    \"\"\"", " \u00a0f(\n x\n\t)\u3000 ", "a\n", "\n"}
	runs := []string{"main", "", "fn -> f()", "bank.main", "a\tb", "{x}", "a|b", "naïve"}
	for _, run := range runs {
		x.write("replay", textCase{"run": []byte(run), "header": []byte(ReplayDiffHeader(run))})
	}
	words := []string{"", "a", "b", "one", "two", "three", "total: 5", "total: 5 ", "tab\t", " \t ", "cr\r", "mid\rdle", "\r", "żółw", "👩‍💻", "a\tb", "\xff", "\u00a0"}
	line := func(few int) string { return words[x.rnd.Intn(few)] }
	finish := func(lines []string) string {
		s := strings.Join(lines, "\n")
		if x.rnd.Intn(3) > 0 {
			s += "\n"
		}
		return s
	}
	lines := func(n, few int) []string {
		out := make([]string, n)
		for i := range out {
			if out[i] = line(few); x.rnd.Intn(2) == 0 {
				out[i] = fmt.Sprintf("line %d", i)
			}
		}
		return out
	}
	// edited is ls with some lines removed, added, changed and moved.
	edited := func(ls []string, edits, few int) []string {
		out := slices.Clone(ls)
		for range edits {
			at := x.rnd.Intn(len(out) + 1)
			switch {
			case at == len(out) || x.rnd.Intn(4) == 0:
				out = slices.Insert(out, at, line(few))
			case x.rnd.Intn(3) == 0:
				out = slices.Delete(out, at, at+1)
			case x.rnd.Intn(2) == 0:
				out[at] = line(few)
			default:
				from, n := at, 1+x.rnd.Intn(min(4, len(out)-at))
				moved := slices.Clone(out[from : from+n])
				out = slices.Delete(out, from, from+n)
				out = slices.Insert(out, x.rnd.Intn(len(out)+1), moved...)
			}
		}
		return out
	}
	sides := func(expected, actual string) *AssertionStringDiff {
		d := &AssertionStringDiff{ActualExpr: x.pick(exprs), Actual: actual, ExpectedExpr: x.pick(exprs), Expected: expected}
		if x.rnd.Intn(2) == 0 {
			d.ExpectedLine = 1 + x.rnd.Intn(1200)
		}
		if x.rnd.Intn(5) == 0 {
			d.Header = ReplayDiffHeader(x.pick(runs))
		}
		return d
	}
	for i := range 5000 {
		few := 2 + x.rnd.Intn(len(words)-1)
		ls := lines(x.rnd.Intn(4+i/50), few)
		x.diff(sides(finish(ls), finish(edited(ls, x.rnd.Intn(8), few))))
	}
	for range 1000 {
		few := 2 + x.rnd.Intn(4)
		x.diff(sides(finish(lines(x.rnd.Intn(12), few)), finish(lines(x.rnd.Intn(12), few))))
	}
	// Around diffMaxCells, 1<<20: at it, one line past it, and past it with
	// the lines around the change alike.
	for _, size := range [][2]int{{1024, 1024}, {1024, 1025}, {1025, 1024}, {64, 16384}, {16385, 64}, {1, 9000}, {2000, 2000}, {0, 3000}} {
		for _, around := range []int{0, 1, 5} {
			same := lines(around, 4)
			side := func(first string, n int) string {
				if n == 0 {
					return finish(append(slices.Clone(same), same...))
				}
				middle := lines(n, 6)
				middle[0], middle[n-1] = first, first
				return strings.Join(slices.Concat(same, middle, same), "\n") + "\n"
			}
			x.diff(sides(side("expected edge", size[0]), side("actual edge", size[1])))
		}
	}
}

func (x *textExporter) hashes() {
	saved := hashKey
	defer setHashKey(saved)
	words := func() uint64 {
		switch x.rnd.Intn(4) {
		case 0:
			return uint64(x.rnd.Intn(4))
		case 1:
			return math.MaxUint64 - uint64(x.rnd.Intn(4))
		}
		return x.rnd.Uint64()
	}
	for _, seed := range []string{testHashSeed, "another seed", ""} {
		x.t.Setenv(hashSeedEnv, seed)
		setHashKey(loadHashKey())
		x.write("key", textCase{"seed": []byte(seed), "key": []string{
			hex64(hashKey.sip0), hex64(hashKey.sip1), hex64(hashKey.mix0), hex64(hashKey.mix1)}})
		hash := func(s string) {
			x.write("hash", textCase{"seed": []byte(seed), "text": []byte(s), "hash": hex64(HashString(s))})
		}
		for n := range 66 {
			b := make([]byte, n)
			hash(string(b))
			x.rnd.Read(b)
			hash(string(b))
		}
		for range 600 {
			hash(x.mixed(1+x.rnd.Intn(20), textPieces...))
		}
		for range 40 {
			b := make([]byte, 1000+x.rnd.Intn(20000))
			x.rnd.Read(b)
			hash(string(b))
		}
		for range 1000 {
			a, b := words(), words()
			x.write("mix", textCase{"seed": []byte(seed), "a": hex64(a), "b": hex64(b),
				"mix": hex64(HashMix(a, b)), "split": hex64(splitMix64(a)), "int": hex64(HashInt(int64(a)))})
		}
	}
	floats := []float64{0, math.Copysign(0, -1), 1, -1, math.Inf(1), math.Inf(-1), math.NaN(), math.MaxFloat64, math.SmallestNonzeroFloat64}
	for _, v := range floats {
		x.write("float", textCase{"bits": hex64(math.Float64bits(v)), "hash": hex64(HashFloat(v))})
	}
	for range 500 {
		bits := x.rnd.Uint64()
		if x.rnd.Intn(4) == 0 {
			bits |= 0x7ff << 52 // a NaN, of some payload and sign
		}
		x.write("float", textCase{"bits": hex64(bits), "hash": hex64(HashFloat(math.Float64frombits(bits)))})
	}
	x.write("constants", textCase{"tuple": hex64(HashTupleSeed), "unit": hex64(HashUnit(Unit{})), "seed": []byte(testHashSeed)})
}
