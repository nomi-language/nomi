package stdstrings

import (
	"bufio"
	"encoding/json"
	"fmt"
	"io/fs"
	"maps"
	"math/rand"
	"os"
	"path/filepath"
	"regexp"
	"regexp/syntax"
	"runtime"
	"slices"
	"strconv"
	"strings"
	"testing"
	"unicode"
	"unicode/utf8"

	"github.com/nomi-language/nomi/internal/stdregex"
)

// TestRegexTables writes the Unicode classes a pattern can name and the case
// orbits, for the Rust engine's regular expressions
// (rust/nomi-regex/src/tables.rs). It runs only when NOMI_REGEX_TABLES names
// the file to write, an absolute path.
func TestRegexTables(t *testing.T) {
	path := os.Getenv("NOMI_REGEX_TABLES")
	if path == "" {
		t.Skip("writes the Rust regular expressions' tables; set NOMI_REGEX_TABLES to the file to write")
	}
	var b strings.Builder
	fmt.Fprintf(&b, `//! Unicode classes and case orbits, written by TestRegexTables
//! (internal/stdstrings/regexexport_test.go). Do not edit:
//! docs/contributing/harnesses.md ("Regex") says how to write them again.
//!
//! They are Go's unicode package's: %s, Unicode %s.
//!
//! Each table is sorted, and a range holds its last code point.
`, runtime.Version(), unicode.Version)
	cells := func(head string, cells []string) {
		b.WriteString("\n" + head + " = &[")
		width := 100
		for _, cell := range cells {
			if width += len(cell) + 2; width > 100 {
				b.WriteString("\n   ")
				width = 5 + len(cell)
			}
			b.WriteString(" " + cell + ",")
		}
		b.WriteString("\n];\n")
	}

	var folds []string
	for r := rune(0); r <= unicode.MaxRune; r++ {
		if next := unicode.SimpleFold(r); next != r {
			folds = append(folds, fmt.Sprintf("(%#x, %#x)", r, next))
		}
	}
	cells("/// Each code point with another case, and the next of its orbit.\npub(crate) static FOLDS: &[(u32, u32)]", folds)

	// Names that name one class share its table.
	tables := map[string]string{}
	table := func(pattern string) string {
		var ranges []string
		members := classMembers(t, pattern)
		for i := 0; i < len(members); i += 2 {
			ranges = append(ranges, fmt.Sprintf("(%#x, %#x)", members[i], members[i+1]))
		}
		text := strings.Join(ranges, ",")
		if tables[text] == "" {
			tables[text] = fmt.Sprintf("CLASS_%d", len(tables))
			cells(fmt.Sprintf("static %s: &[(u32, u32)]", tables[text]), ranges)
		}
		return tables[text]
	}
	var classes []string
	for _, name := range unicodeClassNames(t) {
		classes = append(classes, fmt.Sprintf("(%q, %s, %s)", name, table(`\p{`+name+`}`), table(`(?i)\p{`+name+`}`)))
	}
	cells(`/// Each class by its name, without spaces, hyphens and underscores and with
/// only its first letter upper case: its members, and those with their other
/// cases.
#[allow(clippy::type_complexity)]
pub(crate) static UNICODE_CLASSES: &[(&str, &[(u32, u32)], &[(u32, u32)])]`, classes)
	if err := os.WriteFile(path, []byte(b.String()), 0o644); err != nil {
		t.Fatal(err)
	}
}

// unicodeClassNames is every name `\p{name}` takes, as Go looks one up: without
// spaces, hyphens and underscores, and with only its first letter upper case.
func unicodeClassNames(t *testing.T) []string {
	names := []string{"Any", "Ascii", "Assigned"}
	names = slices.AppendSeq(names, maps.Keys(unicode.Categories))
	names = slices.AppendSeq(names, maps.Keys(unicode.Scripts))
	names = slices.AppendSeq(names, maps.Keys(unicode.CategoryAliases))
	for i, name := range names {
		name = strings.ToLower(strings.NewReplacer("_", "", "-", "", " ", "").Replace(name))
		names[i] = strings.ToUpper(name[:1]) + name[1:]
	}
	slices.Sort(names)
	names = slices.Compact(names)
	for _, name := range names {
		if _, err := regexp.Compile(`\p{` + name + `}`); err != nil {
			t.Errorf("a class of package unicode that Go's regexp does not know: %v", err)
		}
	}
	return names
}

// classMembers is the ranges of a pattern that is one class, each its first
// and last code point.
func classMembers(t *testing.T, pattern string) []rune {
	re, err := syntax.Parse(pattern, syntax.Perl)
	if err != nil {
		t.Fatal(err)
	}
	switch {
	case re.Op == syntax.OpCharClass:
		return re.Rune
	case re.Op == syntax.OpAnyChar:
		return []rune{0, unicode.MaxRune}
	case re.Op == syntax.OpLiteral && len(re.Rune) == 1 && re.Flags&syntax.FoldCase == 0:
		return []rune{re.Rune[0], re.Rune[0]}
	}
	t.Fatalf("%s is no class: %v", pattern, re)
	return nil
}

// TestRegexExport writes what the functions behind std's Regex and
// String.captures answer to the file NOMI_REGEX_EXPORT names, an absolute
// path, one JSON object to a line, for the Rust engine's to answer the same
// (rust/nomi-regex/tests/differential.rs). Without the variable it is
// skipped. The cases are drawn from a fixed seed, so two runs of one
// toolchain over one tree write one file.
//
// Every text is its bytes in base64. An Option is a list of none or one.
func TestRegexExport(t *testing.T) {
	path := os.Getenv("NOMI_REGEX_EXPORT")
	if path == "" {
		t.Skip("writes the regular expressions' answers for the Rust engine; set NOMI_REGEX_EXPORT to the file to write")
	}
	f, err := os.Create(path)
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	w := bufio.NewWriter(f)
	x := &regexExporter{t: t, enc: json.NewEncoder(w), rnd: rand.New(rand.NewSource(20261227)), counts: map[string]int{}, errors: map[string]int{}}

	x.handPicked()
	x.repositoryPatterns()
	x.limits()
	x.unicodeClasses()
	x.caseOrbits()
	x.references()
	for _, shape := range regexShapes {
		x.generated(shape)
	}
	if err := w.Flush(); err != nil {
		t.Fatal(err)
	}
	total := 0
	for _, op := range slices.Sorted(maps.Keys(x.counts)) {
		t.Logf("%s: %d", op, x.counts[op])
		total += x.counts[op]
	}
	t.Logf("%d cases of %d patterns", total, x.counts["compile"])
	for _, kind := range slices.Sorted(maps.Keys(x.errors)) {
		t.Logf("%q: %d patterns", kind, x.errors[kind])
	}
	for _, kind := range []syntax.ErrorCode{
		syntax.ErrInvalidCharRange, syntax.ErrInvalidEscape, syntax.ErrInvalidNamedCapture,
		syntax.ErrInvalidPerlOp, syntax.ErrInvalidRepeatOp, syntax.ErrInvalidRepeatSize,
		syntax.ErrMissingBracket, syntax.ErrMissingParen, syntax.ErrMissingRepeatArgument,
		syntax.ErrTrailingBackslash, syntax.ErrUnexpectedParen, syntax.ErrNestingDepth, syntax.ErrLarge,
	} {
		if x.errors[string(kind)] == 0 {
			t.Errorf("no pattern fails with %q", kind)
		}
	}
}

type regexExporter struct {
	t      *testing.T
	enc    *json.Encoder
	rnd    *rand.Rand
	counts map[string]int
	// errors is how many patterns failed to compile, by the kind of error.
	errors map[string]int
}

// regexCase is one line: its function, and what the function took and
// answered.
type regexCase map[string]any

func (x *regexExporter) write(op, pattern string, c regexCase) {
	c["op"] = op
	c["pattern"] = []byte(pattern)
	x.counts[op]++
	if err := x.enc.Encode(c); err != nil {
		x.t.Fatal(err)
	}
}

// octets is texts for JSON to write in base64.
func octets(texts []string) [][]byte {
	out := make([][]byte, len(texts))
	for i, s := range texts {
		out[i] = []byte(s)
	}
	return out
}

// options is a match's groups, each a list of none or one.
func options(groups []*string) [][][]byte {
	out := make([][][]byte, len(groups))
	for i, g := range groups {
		out[i] = [][]byte{}
		if g != nil {
			out[i] = [][]byte{[]byte(*g)}
		}
	}
	return out
}

// compile writes whether pattern compiles, with its groups' names or the
// error's text, and answers the regex, nil when it does not.
func (x *regexExporter) compile(pattern string) *stdregex.Regex {
	if !utf8.ValidString(pattern) {
		x.t.Fatalf("no String of the Rust engine is %q", pattern)
	}
	re, err := stdregex.HostCompile(pattern)
	if err != nil {
		x.errors[string(err.(*syntax.Error).Code)]++
		x.write("compile", pattern, regexCase{"error": []byte(err.Error())})
		return nil
	}
	if stdregex.HostPattern(re) != pattern {
		x.t.Errorf("the pattern of %q is %q", pattern, stdregex.HostPattern(re))
	}
	x.write("compile", pattern, regexCase{"names": octets(re.GroupNames())})
	return re
}

// all writes what every function answers for pattern over each text.
func (x *regexExporter) all(pattern string, texts ...string) {
	re := x.compile(pattern)
	if re == nil {
		return
	}
	for _, text := range texts {
		c := func(answer any) regexCase { return regexCase{"text": []byte(text), "answer": answer} }
		x.write("contained_in", pattern, c(stdregex.HostMatch(re, text)))
		x.write("prefix_of", pattern, c(stdregex.HostPrefixOf(re, text)))
		x.suffixOf(re, pattern, text)
		found := []string{}
		if match := stdregex.HostFind(re, text); match != nil {
			found = append(found, *match)
		}
		x.write("find_in", pattern, c(octets(found)))
		x.write("find_all_in", pattern, c(octets(stdregex.HostFindAll(re, text))))
		x.write("split_in", pattern, c(octets(stdregex.HostSplit(re, text))))
		x.replace(re, pattern, text, "<$0|$1>")
		x.replace(re, pattern, text, regexTemplates[x.rnd.Intn(len(regexTemplates))])
		one := [][][][]byte{}
		if groups := HostCaptures(text, re); groups != nil {
			one = append(one, options(*groups))
		}
		x.write("capture_groups", pattern, c(one))
		every := [][][][]byte{}
		for _, groups := range HostCapturesAll(text, re) {
			every = append(every, options(groups))
		}
		x.write("capture_groups_all", pattern, c(every))
	}
}

func (x *regexExporter) replace(re *stdregex.Regex, pattern, text, template string) {
	x.write("replace_in", pattern, regexCase{
		"text": []byte(text), "template": []byte(template), "answer": []byte(stdregex.HostReplace(re, text, template)),
	})
}

// suffixOf writes HostSuffixOf's answer, or the text it panics with: a
// pattern's, the first time a regex is asked, and a nil pointer's after that.
func (x *regexExporter) suffixOf(re *stdregex.Regex, pattern, text string) {
	c := regexCase{"text": []byte(text)}
	defer func() {
		if p := recover(); p != nil {
			c["error"] = []byte(fmt.Sprint(p))
		}
		x.write("suffix_of", pattern, c)
	}()
	c["answer"] = stdregex.HostSuffixOf(re, text)
}

// regexTemplates are the replacements `$` is read in.
var regexTemplates = []string{
	"", "-", "[$0]", "<$1>", "${1}x", "$1x", "$$1", "$$$1", "$", "a$", "${", "${1", "$ 1", "${}", "${1 }", "${ 1}", "$name", "${name}!",
	"$2$1", "$01", "${01}", "$00", "$3", "$10", "$999999999", "$1000000000", "$99999999999999999999", "${name-}", "$name-$1",
	"$n", "${x}", "$_", "$é", "é${1}é", "$1é", "${2}${2}", "$\u0663", "$1$", "$1$$", "\\1", "&", "$1\n$2",
}

// regexTexts are matched against every hand-picked pattern and every one of
// the repository.
var regexTexts = []string{
	"", "a", "abc", "aabbaab xyz", "ab12 cd_34\nline two\n", "\n\na\n", "héé ſKk\u212ak \u212a日本語\ufffd😀 end",
	"2024-05-17 ann@example.com +1 (555) 010-9999", "x*y+z?.|[q]{2,3}\\d^$",
}

// handPicked writes a pattern for each form of the syntax Go documents
// (regexp/syntax, doc.go), and for each kind of error.
func (x *regexExporter) handPicked() {
	for _, pattern := range []string{
		// Single characters and composites.
		``, `.`, `(?s).`, `(?s).*`, `.*`, `abc`, `a.c`, `日本`, `[abc]`, `[^abc]`, `[a-z]+`, `[^a-z]+`, `a|b`, `ab|a`, `a|ab`, `(?:a|ab)(?:c|bcd)?`,
		`|a`, `a|`, `a||b`, `|`, `||`, `(|a)`, `(a|)`, `(|a)*`, `(|a)+`, `(a|)+`, `()`, `()*`, `()+`, `(?:)`, `(?:)*`, `(?:|)`, `(a||b)*`,
		// Repetitions.
		`a*`, `a+`, `a?`, `a*?`, `a+?`, `a??`, `a{2}`, `a{2,}`, `a{1,2}`, `a{0,2}`, `a{0,}`, `a{1,}`, `a{0}`, `a{0,0}`, `a{1}`, `a{2}?`, `a{2,}?`, `a{1,2}?`, `a{0,2}?`,
		`(a){0}`, `(a){0}(b)`, `(a){0,0}(?P<n>b)|(c)`, `((a){0}|b)+`, `(a*)*`, `(a*)+`, `(a*?)*`, `(a*)*?`, `(a+)+`, `(a?)*`, `(a?)+?`, `(a|b)*`, `(a|b*)*`, `(a*|b)*`, `(a*|b)+`, `(a|(b))*`, `((a)|b)*`,
		`(a*){2}`, `(a|b*){2,3}`, `(?:a?){3}`, `(a?){2,}`, `(?:a{2}){2}`, `(?:a*){0,3}?b`, `(ab?){2}`, `.{3}`, `(?:..)+`, `a*b*?c`, `(?:(a)|b)*`, `(?:(a)|(b)|(c))+`, `(a)*?b`,
		`(\b)*`, `(\b){3}`, `(^)*`, `(^a)*`, `($)*`, `(?:^)+a`, `(\ba|\Bb)*`, `(a|^)*`, `(|\bx)*`,
		`a{,2}`, `a{`, `a{}`, `a{x}`, `a{1`, `a{1,`, `a{1,2`, `a{1,x}`, `a{01}`, `a{1,02}`, `{`, `}`, `{1}x{,`, `a{ 1}`, `a{1 }`, `a{-1}`,
		// Groups and flags.
		`(a)(b)(c)`, `((a)(b))`, `(?:a)(b)`, `(?P<x>a)(?P<y>b)?`, `(?<x>a)`, `(?P<x>a)|(?P<x>b)`, `(?P<x>a)(?P<x>b)`, `(?P<1>a)(?P<01>b)`, `(?P<name>b)`, `(?<name>[a-z]+)[ @](?<x>.)?`, `(?P<_>a)`,
		`(?i)abc`, `(?i:a)b`, `a(?i)b`, `(a(?i)b)c`, `(?i)a(?-i)b`, `(?i)ſ`, `(?i)K`, `(?i)\x{212a}s`, `(?i)É`, `(?i)[^k]`, `(?i)[j-l]`, `(?i)straße`, `(?i)[[:upper:]]+`, `(?i)[[:^lower:]]`, `(?i)\w+`, `(?i)\W+`, `(?i)[\W]`, `(?i)[^\W]`, `(?i)[^\w]+`,
		`(?m)^`, `(?m)$`, `(?m)^.*$`, `(?m)^$`, `(?m)\A`, `(?m)\z`, `(?m)^a$`, `(?m)(^|\n)a`, `(?m)(?-m)^a`, `(?m:^)a`, `(?s)a.b`, `(?s-s:.)+`, `(?s)(?-s).+`, `(?-s).`,
		`(?U)a*`, `(?U)a*?`, `(?U)a+b?`, `(?U)a{1,3}`, `(?U:a+)a*`, `(?U)(?-U)a+`, `(?imsU)A.*$`, `(?ims-U:A.*$)`, `(?i-i)a`, `(?)a`, `(?:(?i))a`, `(?im-s:^A.)`, `(?ii)a`,
		// Empty strings.
		`^`, `$`, `^$`, `^a`, `a$`, `\A`, `\z`, `\Aa`, `c\z`, `\b`, `\B`, `\bab`, `ab\b`, `\Ba`, `\b\b`, `\b\B`, `\B\B`, `\bé`, `é\b`, `\B.`, `.\B`, `\b.`, `\w+\b`, `(?:^|,)`, `a^`, `$a`, `^^a$$`, `^*`, `$*`, `\b*`, `\B+`, `^?a`, `(^a|b$)`,
		// Escape sequences.
		`\a\f\t\n\r\v`, `\t|\n`, `[\a\f\t\n\r\v]`, `\.\*\+\?\(\)\|\[\]\{\}\^\$\\`, `\!\"\#\%\&\'\,\-\/\:\;\<\=\>\@\_\~`, "\\`", "\\\n", `\ `, `\0`, `\07`, `\012`, `\0123`, `\08`, `\101`, `\141+`, `\377`, `\777`, `[\0-\177]+`, `[\101-\132]`,
		`\x41`, `\x61+`, `\x{61}`, `\x{0061}`, `\x{000000000061}`, `\x{1F600}`, `\x{10FFFF}`, `[\x{100}-\x{10ffff}]+`, `\x{D800}`, `[\x{D800}-\x{DFFF}]`, `[^\x{D800}-\x{DFFF}]+`, `[\x{D700}-\x{E100}]`, `a\x{DFFF}?b`, `\x{FFFD}`, `[\x{fffd}]`, "\ufffd", `(?i)\x{D800}a|a`, `a|\x{DC00}`,
		`\Q`, `\Q\E`, `\Qa.c\E`, `\Qa.c`, `\Q*+?{[\Eq`, `\Qab\E+`, `a\Q\Eb`, `\Q\\E`, `\Q\\\E`, `\Qa\`, `\Qa\nb\E`, `\E`, `\Qa\E\E`, `x\Q\E*`, `(\Qa\E)`, `(\Qa)\E`, `\Q日本\E`, `(?i)\QAB\E`,
		// Classes.
		`\d+`, `\D+`, `\s+`, `\S+`, `\w+`, `\W+`, `[\d]`, `[^\d]+`, `[\D]`, `[^\D]`, `[\d\s]+`, `[\w-]+`, `[\w-a]+`, `[a-\d]`, `[^\S\s]`, `[\S\s]+`, `[^\D\d]`, `[\W\w]`,
		`[]a]`, `[]]`, `[^]a]+`, `[]-a]`, `[a-]`, `[-a]`, `[a-b-c]`, `[a-b-]`, `[--/]`, `[^-]+`, `[^^]`, `[a^]`, `[[]`, `[[a]`, `[[:]`, `[[:a]`, `[[:alpha]`, `[a[:digit:]]+`, `[:alpha:]`, `[[:alpha:][:digit:]]+`, `[^[:space:]]+`, `[[:word:]]+`, `[.*]`, `[$^]`, `[\]]`, `[\^a]`, `[\-a]`, `[\\]`, `[a\-z]+`, `[\x41-\x{43}]`, `[α-ω]`, `[é-ü]+`, `[&&a]`, `[a&&b]`, `[a--b]`, `[a~~b]`, `[a||b]`, `[#a b]+`,
		`\pL`, `\PL+`, `\pN+`, `\p{L}`, `\p{^L}`, `\P{^L}+`, `\p{Greek}`, `\P{Greek}`, `\p{Lu}`, `(?i)\p{Lu}+`, `(?i)\P{Lu}`, `(?i)[^\p{Lu}]`, `[\p{Lu}\d]+`, `[^\p{Lu}]+`, `[\PL]`, `\p{Uppercase_Letter}`, `\p{uppercase letter}`, `\p{LC}`, `\p{lc}`, `\p{han}+`, `\p{HAN}`, `\p{ H-a_n }`, `\p{Any}`, `\P{Any}`, `[\P{Any}]`, `[\P{Any}a]`, `\p{ASCII}+`, `(?i)\p{ascii}+`, `\p{Assigned}`, `\P{Assigned}`, `\p{Cn}`, `\p{Cs}`, `\p{Latin}+`, `\p{Zs}`, `\pZ`, `\p{Old_Italic}`, `\p{^Any}|a`, `(?:\P{Any})*a`, `(\P{Any})?b`,
		// Alternations Go factors.
		`abc|abd`, `abc|ab|a`, `a|ab|abc`, `abc|abd|aef|bcx|bcy`, `(?i)abc|ABD|abE`, `(?i:a)b|ab`, `[ab]c|[ab]d`, `[ab]|[ab]c`, `.c|.d`, `a{2}|a{2}b`, `[a-c]{2}x|[a-c]{2}y`, `a*b|a*c`, `(a)b|(a)c`, `a+?b|a+?c`, `(?:a|b)|(?:c|d)`, `[ab]|c|[d-f]`, `a|.|\n`, `.|\n`, `a|(?s:.)`, `a|(?i:a)`, `(?i:a)|a`, `a|(?i)b|C`, `^a|^b`, `$|a$`, `ab|ab|`, `x|(?:|)|y`, `(?:xa|xb|y)|(?:xc|z)`, `\n|[^\n]`, `(?:ab|ac)*|ad`,
		`foo|foobar|foobarbaz`, `(foo|foobar)(baz)?`, `samwise|sam`, `(?:sam|samwise) x`,
		// Everyday ones.
		`(\d{4})-(\d\d)-(\d\d)`, `(?P<name>\w+)@(?P<x>[\w.]+)`, `\w+@\w+\.\w+`, `,\s*`, `\s*[,;]\s*`, `^\s+|\s+$`, `"([^"\\]|\\.)*"`, `(\w+)\s+(\w+)`, `(?i)^(line)\b.*$`, `^(?:(\+\d+) )?\(?(\d{3})`, `[+-]?\d+(\.\d+)?([eE][+-]?\d+)?`,
	} {
		x.all(pattern, regexTexts...)
	}
	for _, pattern := range []string{
		`(`, `)`, `(a`, `a)`, `(a))`, `((a)`, `(a|b|`, `a|b|)`, `(?:`, `(?i:a`, `a(b`, `)(`, `[a`, `[`, `[^`, `[]`, `[^]`, `[a-`, `[a-z`, `([a-z)`, `[\`, `[a-\`, `[a\]`, `[[:alpha:]`, `[\d`, `日[本`,
		`[b-a]`, `[é-a]`, `[a-Z]`, `(?i)[a-Z]`, `[\d-\s]z-a]`, `[z-\x41]`, `[[:foo:]]`, `[[:Alpha:]]`, `[[::]]`, `[[:^:]]`, `[a[:日本:]b]`, `[[:^^alpha:]]`, `[[: alpha:]]`,
		`\pX`, `\p`, `\P`, `[\p]`, `\p{`, `\p{}`, `\p{Foo}`, `\P{Foo}`, `\p{^Foo}`, `\p{^}`, `\p{^^L}`, `\p{L`, `[\p{L]`, `[\pX]`, `\p日`, `\p{日}`, `\pl`, `\p^L`, `\p{Script=Greek}`, `\p{L}}\p{Is_L}`, `\p{ }`,
		`\`, `a\`, `(\`, `\1`, `\8`, `\9`, `(a)\1`, `\10`, `\18`, `\C`, `\G`, `\Z`, `\R`, `\X`, `\K`, `\h`, `\N`, `\e`, `\u0041`, `\U`, `\c`, `\y`, `\k<a>`, `\i`, `\é`, `[\é]`, `[\b]`, `[\A]`, `[\z]`, `[\Q]\E]`, `[\8]`, `\x`, `\x4`, `\x4g`, `\xg4`, `\x{`, `\x{}`, `\x{4`, `\x{4g}`, `\x{110000}`, `\x{fffffffffffffffffff}`, `\x日1`, `\x4日`, `\x{日}`, `[\x]`, `\x{ 41}`,
		`*`, `+`, `?`, `*a`, `(*a)`, `(+)`, `(?:?)`, `a|*`, `a|+b`, `(|*)`, `{1}`, `{1,2}?`, `(?i)*`, `(?i){2}`, `\Q\E*`, `^*??`, `??`,
		`a**`, `a*+`, `a+*`, `a++`, `a?*`, `a???`, `a*??`, `a+?+`, `a{2}*`, `a{2}{3}`, `a{2}?{3}`, `a*{2}`, `a{1}{2}.{3}`, `a{2}??`, `a**?b`, `\b**`,
		`a{1001}`, `a{1001,}`, `a{1,1001}`, `a{2,1}`, `a{2,1}?`, `a{0,1001}`, `a{99999999}`, `a{100000000}`, `a{999999999}`, `a{1000000000}`, `a{9876543210}`, `a{1,9876543210}`, `a{9876543210,2}`, `a{99999999999999999999999999,}`, `{1001}`, `(a{100}){11}`, `(a{100}){11}?b`, `((a{10}){10}){11}`, `(a{2}){501}`, `(a{2,}){501}`, `(a{501}){2,}`, `(a{501}b){0,2}`, `((((((((((x{2}){2}){2}){2}){2}){2}){2}){2}){2}){2})`,
		`(?`, `(?P`, `(?P<`, `(?P<a`, `(?P<a>`, `(?P<a>b`, `(?P<>a)`, `(?P<a b>c)`, `(?P<é>a)`, `(?P<a-b>c)`, `(?P=a)`, `(?P>a)`, `(?P!a)`, `(?<`, `(?<a`, `(?<>a)`, `(?<a`, `(?<=a)b`, `(?<!a)b`, `(?<!a>b)`, `(?<日>b)`, `(?'a'b)`,
		`(?=a)`, `(?!a)`, `(?>a)`, `(?#a)`, `(?|a)`, `(?&a)`, `(?1)`, `(?R)`, `(?x)a`, `(?x:a)`, `(?i`, `(?i-`, `(?-)`, `(?-:a)`, `(?--i)`, `(?i-)`, `(?i--s)`, `(?i-s-m)`, `(?-i-)`, `(?a)`, `(?u)`, `(?日)`, `(?i日)`, `(? i)`, `(?:a`, `(?imsUx)`, `(?is-:a)`, `(?^i)`,
	} {
		x.all(pattern, regexTexts[2], regexTexts[4])
	}
	// The only `\B` in these texts is between the octets of a character, where
	// Go never looks.
	for _, pattern := range []string{`b\x{212a}b|\B`, `(b日)b|\B`, `\B|b(.)b`, `\B`, `(\B)*?b$`} {
		x.all(pattern, "b\u212ab", "b日b", "bé", "éb")
	}
}

// repositoryPatterns writes every pattern written in the repository's Nomi
// sources and documents: in a `Regex` literal or in a call of
// `Regex.compile`.
func (x *regexExporter) repositoryPatterns() {
	root, err := filepath.Abs("../..")
	if err != nil {
		x.t.Fatal(err)
	}
	written := regexp.MustCompile("(?s)\\bRegex(?:`([^`]*)`|\"((?:[^\"\\\\\n]|\\\\.)*)\"|\\.compile\\(\\s*(?:\"((?:[^\"\\\\\n]|\\\\.)*)\"|`([^`]*)`))")
	seen := map[string]bool{}
	files := 0
	err = filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.IsDir() {
			if name := d.Name(); path != root && (strings.HasPrefix(name, ".") || name == "node_modules" || name == "target" || name == "dist") {
				return filepath.SkipDir
			}
			return nil
		}
		switch filepath.Ext(path) {
		case ".nomi", ".md", ".mdx":
		default:
			return nil
		}
		source, err := os.ReadFile(path)
		if err != nil {
			return err
		}
		found := written.FindAllSubmatch(source, -1)
		if len(found) > 0 {
			files++
		}
		for _, m := range found {
			pattern := string(m[1]) + string(m[4])
			if quoted := string(m[2]) + string(m[3]); quoted != "" {
				pattern = quoted
				if text, err := strconv.Unquote(`"` + quoted + `"`); err == nil {
					pattern = text
				}
			}
			seen[pattern] = true
		}
		return nil
	})
	if err != nil {
		x.t.Fatal(err)
	}
	x.t.Logf("%d patterns written in %d files of the repository", len(seen), files)
	if len(seen) < 100 {
		x.t.Errorf("only %d patterns found in the repository", len(seen))
	}
	for _, pattern := range slices.Sorted(maps.Keys(seen)) {
		x.all(pattern, regexTexts...)
	}
}

// limits writes patterns at each limit Go sets, and just past it.
func (x *regexExporter) limits() {
	many := strings.Repeat("a", 1001)
	for _, pattern := range []string{
		`a{1000}`, `a{999,1000}`, `a{0,1000}`, `a{1000,}`, `a{0,1000}?`, `(a{10}){100}`, `((a{10}){10}){10}`, `(?:a?){1000}`, `(a|b){500}`, `(a*){1000}`,
		`(?:a{0,2}){500}`, `(a{1000}){0}b`, `(a{1000}){1}`, `(a{1000}){0,1}`, `(a{500}){2,}`, `(a{1000})*`, `(a{1000})+`, `[ab]{1000}`, `.{1000}`, `(a){1000}`, `\w{1000}`, `(?i)[a-c]{999}`, `\pL{200}`,
	} {
		x.all(pattern, "", "b", many[:999], many[:1000], many)
	}
	nest := func(open, close string) func(int) string {
		return func(n int) string { return strings.Repeat(open, n) + "a" + strings.Repeat(close, n) }
	}
	again := func(open, piece, close string) func(int) string {
		return func(n int) string { return open + strings.Repeat(piece, n) + close }
	}
	// Each is a pattern of a size, which Go accepts up to one size. What is
	// repeated no times costs no more than the reading of it.
	for _, build := range []func(int) string{
		nest("(", ")"), nest("(?:", ")*"), nest("(?:", ")?"), nest("(?:b", ")+c"), nest("((?:", "){1})"), nest("(b|c(", "))"),
		again("(?:", "a{1000}", "){0}"), again("(?:", "(xx?){1000}", "){0}"), again("(?:(?:", "(xx?)", "){1000}){0}"), again("(?:", "(?:a|bc*){0,1000}", "){0}b"),
		again("(?:", "(a(b)+){500,}|", "x){0}"), again("(?:", `\pL`, "){0}"), again("(?:", `[^\pL]x`, "){0}"), again("(?:", `(?i)\p{Lu}|`, "a){0}"),
	} {
		least, most := 0, 1
		compiles := func(n int) bool {
			_, err := regexp.Compile(build(n))
			return err == nil
		}
		for compiles(most) {
			least, most = most, 2*most
			if most > 1<<20 {
				x.t.Fatalf("no limit on %.40q", build(1))
			}
		}
		for most-least > 1 {
			if mid := (least + most) / 2; compiles(mid) {
				least = mid
			} else {
				most = mid
			}
		}
		x.all(build(least), "", "aab")
		x.all(build(least - 1))
		x.all(build(most))
		x.all(build(most + 1))
	}
}

// unicodeClasses writes each class a name gives, with and without case, over
// a text of every code point at an edge of one of its ranges.
func (x *regexExporter) unicodeClasses() {
	for _, name := range unicodeClassNames(x.t) {
		for _, pattern := range []string{`\p{` + name + `}`, `(?i)\p{` + name + `}`} {
			members := classMembers(x.t, pattern)
			var text strings.Builder
			for i := 0; i < len(members); i += 2 {
				for _, r := range []rune{members[i] - 1, members[i], members[i+1], members[i+1] + 1} {
					if utf8.ValidRune(r) {
						text.WriteRune(r)
					}
				}
			}
			for _, pattern := range []string{pattern + `+`, strings.Replace(pattern, `\p`, `\P`, 1)} {
				re := x.compile(pattern)
				x.write("find_all_in", pattern, regexCase{"text": []byte(text.String()), "answer": octets(stdregex.HostFindAll(re, text.String()))})
			}
		}
	}
	for _, name := range []string{"alnum", "alpha", "ascii", "blank", "cntrl", "digit", "graph", "lower", "print", "punct", "space", "upper", "word", "xdigit"} {
		var text strings.Builder
		for r := rune(0); r < 0x180; r++ {
			text.WriteRune(r)
		}
		text.WriteString("\u212a")
		for _, form := range []string{`[[:%s:]]`, `[[:^%s:]]`, `[^[:%s:]]`, `(?i)[[:%s:]]`, `(?i)[[:^%s:]]`, `(?i)[^[:%s:]]+`} {
			x.all(fmt.Sprintf(form, name), text.String())
		}
	}
}

// caseOrbits writes, for each set of code points that differ in case alone,
// a pattern of each in turn over a text of them all.
func (x *regexExporter) caseOrbits() {
	for r := rune(0); r <= unicode.MaxRune; r++ {
		orbit := []rune{r}
		for next := unicode.SimpleFold(r); next != r; next = unicode.SimpleFold(next) {
			orbit = append(orbit, next)
		}
		if len(orbit) == 1 || slices.Min(orbit) != r {
			continue
		}
		text := string(orbit) + string(r-1) + string(slices.Max(orbit)+1) + string(orbit)
		for _, c := range orbit {
			pattern := `(?i)` + string(c)
			re := x.compile(pattern)
			x.write("find_all_in", pattern, regexCase{"text": []byte(text), "answer": octets(stdregex.HostFindAll(re, text))})
		}
	}
}

// references writes every replacement template over groups that are named,
// share a name, take no part, and are not there.
func (x *regexExporter) references() {
	for _, pattern := range []string{`(a)|(?P<name>b)`, `(?P<name>a)|(?P<name>b)|(?P<n>c)`, `(?P<x>a)(?P<01>b)?(?P<1000000000>c)?`, `(a){0}(b)`, `x*`, `(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)`} {
		re := x.compile(pattern)
		for _, template := range regexTemplates {
			for _, text := range []string{"abc", "abcdefghij", "xaxxb", ""} {
				x.replace(re, pattern, text, template)
			}
		}
	}
}

// regexShape is what patterns made at random are made of, and what the texts
// they are matched against are.
type regexShape struct {
	patterns int
	// atoms are the pieces of a pattern, and repeated those a repetition
	// follows without a group. The more often one is listed, the more often
	// it is drawn.
	atoms, repeated []string
	// letters are the pieces of a text, and lengths the most of them in each
	// text a pattern is given.
	letters []string
	lengths []int
	// changed asks for each pattern again with one character changed. Most
	// of those do not compile.
	changed bool
}

// regexShapes are a small alphabet, where matches are many and close
// together; assertions among characters of several octets, which hold between
// the octets of one if an engine reads them alone; and words in long texts,
// where an engine looks for a literal first.
var regexShapes = []regexShape{
	{
		patterns: 6000,
		atoms: []string{
			"a", "b", "c", "a", "b", "ab", "ba", "A", "k", "é", "日", `\x{e9}`, `\n`, ` `, `1`, ".", "[ab]", "[^a]", "[a-c]", `[^\n]`, `[b\d]`, `[^\W_]`, "[[:alpha:]]", `[é-日]`,
			`\w`, `\W`, `\d`, `\s`, `\S`, `\pL`, `\PL`, `\p{Lu}`, "^", "$", `\b`, `\B`, `\A`, `\z`, `\Qa.\E`, "",
		},
		repeated: []string{"a", "b", "[ab]", ".", `\w`, "é"},
		letters:  []string{"a", "b", "c", "a", "b", "a", "b", "c", "a", "b", "A", "é", "\n", " ", "_", "1", "k", "\u212a", "日", "\ufffd", "😀"},
		lengths:  []int{4, 12, 40},
		changed:  true,
	},
	{
		patterns: 3000,
		atoms:    []string{`\B`, `\B`, `\b`, "日", "é", "b", ".", `\w`, `\W`, `[é-日]`, "", "$", "^", `(?m:^)`, `(?m:$)`, `\z`, "a", "[^b]", `\n`},
		repeated: []string{".", "日", `\W`, `\B`},
		letters:  []string{"日", "é", "b", "a", "b", "😀", "\n", " ", "\u212a"},
		lengths:  []int{8, 8},
	},
	{
		patterns: 1000,
		atoms: []string{
			"foo", "bar", "foobar", "日本", "Foo", "fo", "oo", "x", "é", "foo", "bar", "foobar", `\w`, `[a-z]`, `\s`, ".", `[^x]`, `\pL`, `[fo日]`, `\W`, `\b`, `\B`, `(?m:^)`, "^", "$",
			`\w+foo`, `[a-z ]*bar`, `.*?日本`, `\S+x`, `(?i:foo)`, `.{1,40}`,
		},
		repeated: []string{`\w`, `[a-z]`, `\s`, ".", `[^x]`, `\pL`, "x"},
		letters:  []string{"foo", "bar", "foobar", "日本", "Foo", "fo", "oo", "x", "é", "日", "ſ", "\u212a", " ", " ", "\n", "o", "f", "r", "K", "😀"},
		lengths:  []int{30, 300, 2000},
	},
}

// generated writes the patterns of a shape.
func (x *regexExporter) generated(shape regexShape) {
	pick := func(from ...string) string { return from[x.rnd.Intn(len(from))] }
	text := func(most int) string {
		var b strings.Builder
		for range x.rnd.Intn(most + 1) {
			b.WriteString(pick(shape.letters...))
		}
		return b.String()
	}
	var piece func(depth int) string
	piece = func(depth int) string {
		if depth == 0 {
			return pick(shape.atoms...)
		}
		switch x.rnd.Intn(9) {
		case 0, 1:
			return piece(depth-1) + piece(depth-1)
		case 2:
			return piece(depth-1) + "|" + piece(depth-1)
		case 3:
			return "(" + piece(depth-1) + ")"
		case 4:
			return pick("(?:", "(?:", "(?i:", "(?m:", "(?s:", "(?U:", "(?-i:", "(?i-s:", "(?P<x>", "(?<name>") + piece(depth-1) + ")"
		case 5, 6:
			return pick("(?:", "(", "(") + piece(depth-1) + ")" + pick("*", "+", "?", "{2}", "{1,2}", "{0,2}", "{2,}", "{0}", "{0,1}", "{1}") + pick("", "", "?")
		case 7:
			return "(" + piece(depth-1) + "|" + pick("", piece(depth-1)) + "|" + piece(depth-1) + ")"
		}
		return pick(shape.repeated...) + pick("*", "+", "?", "{2}", "{1,2}", "{0,2}", "{2,}") + pick("", "?")
	}
	changes := []string{"", "(", ")", "[", "]", "{", "}", "*", "+", "?", "|", "\\", "^", "$", "-", ":", "<", ">", "1", ",", "P", "i", "p", "x", "Q", "é"}
	for range shape.patterns {
		pattern := pick("", "", "", "", "(?i)", "(?m)", "(?s)", "(?U)") + piece(1+x.rnd.Intn(5))
		var texts []string
		for _, most := range shape.lengths {
			texts = append(texts, text(most))
		}
		x.all(pattern, texts...)
		if shape.changed {
			letters := []rune(pattern)
			at := x.rnd.Intn(len(letters) + 1)
			changed := string(letters[:at]) + pick(changes...) + string(letters[min(at+x.rnd.Intn(2), len(letters)):])
			x.all(changed, text(12))
		}
	}
}
