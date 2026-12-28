package stdphraseformat_test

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
	"slices"
	"strconv"
	"strings"
	"testing"
	"unicode"

	"github.com/nomi-language/nomi/internal/catalog"
	"github.com/nomi-language/nomi/internal/cldrdata"
	"github.com/nomi-language/nomi/internal/cldrfull"
	"github.com/nomi-language/nomi/internal/mf2"
	"github.com/nomi-language/nomi/internal/stdformat"
	"github.com/nomi-language/nomi/internal/stdphraseformat"
)

// TestPhraseExport writes what the host functions of std/phrase answer to the
// file NOMI_PHRASE_EXPORT names, an absolute path, for the Rust engine's
// phrase crate to answer the same (rust/nomi-phrase/tests/cases.rs). Without
// the variable it is skipped.
//
// A line is one JSON object: the function's name, the name of the program
// whose CLDR data it reads, its arguments and its answer. A text is its bytes
// in base64. A line with a "bundle" gives a program's data first, and one with
// "tables" the phrases and nouns a program carries, which load_raw's first
// argument names. The generated cases are drawn from a fixed seed, so two runs
// write one file.
//
// A NaN and an infinity are written in English and German only, and where no
// digits are grouped: the Go engine panics on their letters in a group, and in
// a locale with digits of its own (rust/go-defects.md). It panics on a number
// literal past the largest Float too, so no case has one.
func TestPhraseExport(t *testing.T) {
	path := os.Getenv("NOMI_PHRASE_EXPORT")
	if path == "" {
		t.Skip("writes the phrase functions' answers for the Rust engine; set NOMI_PHRASE_EXPORT to the file to write")
	}
	f, err := os.Create(path)
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	w := bufio.NewWriter(f)
	x := &phraseExport{t: t, enc: json.NewEncoder(w), rnd: rand.New(rand.NewSource(20261227)),
		data: map[string]*cldrdata.Data{}, counts: map[string]int{}, reasons: map[string]bool{}}
	x.programs()
	x.syntax()
	x.names()
	x.checks()
	x.languages()
	x.catalogs()
	x.agreements()
	x.numbers()
	x.dates()
	x.selections()
	x.nouns()
	x.repository()
	if err := w.Flush(); err != nil {
		t.Fatal(err)
	}
	total := 0
	for _, name := range slices.Sorted(maps.Keys(x.counts)) {
		t.Logf("%s: %d cases", name, x.counts[name])
		total += x.counts[name]
	}
	t.Logf("%d different reasons to refuse an entry", len(x.reasons))
	t.Logf("%d cases; check them with NOMI_PHRASE_CASES=%s cargo test --manifest-path rust/Cargo.toml -p nomi-phrase", total, path)
}

type phraseExport struct {
	t       *testing.T
	enc     *json.Encoder
	rnd     *rand.Rand
	data    map[string]*cldrdata.Data
	counts  map[string]int
	reasons map[string]bool
	tables  int
}

// phraseLocales are locales whose rules differ: digits, separators, signs,
// plural categories, grammar, scripts and calendars. The last are tags no
// program lists.
var phraseLocales = strings.Fields("en en-IN de de-CH fr es pt pt-PT pl ru lt lv sl cs mt ar ar-EG he fa ur ckb hi bn mr my " +
	"sv fi hu nl it cy ga ja zh zh-Hant ko th uk ro hr el tr id en-u-nu-deva th-u-nu-thai sr-Latn-ME ff-Adlm xx")

func (x *phraseExport) line(v any) {
	if err := x.enc.Encode(v); err != nil {
		x.t.Fatal(err)
	}
}

func (x *phraseExport) programs() {
	cldrfull.Resolver = stdformat.ResolveSkeleton
	for _, p := range []struct {
		name   string
		bundle []byte
	}{
		{"full", cldrfull.Bundle(nil, cldrdata.AllParts, nil)},
		{"listed", cldrfull.Bundle([]string{"pl", "de", "ar", "pt-PT"}, cldrdata.AllParts, nil)},
	} {
		d, err := cldrdata.Decode(p.bundle)
		if err != nil {
			x.t.Fatal(err)
		}
		x.data[p.name] = d
		x.line(map[string]any{"data": p.name, "bundle": p.bundle})
	}
}

func texts(from []string) [][]byte {
	out := [][]byte{}
	for _, s := range from {
		out = append(out, []byte(s))
	}
	return out
}

func (x *phraseExport) write(name, data string, want any, args ...any) {
	encoded := func(v any) any {
		switch v := v.(type) {
		case string:
			return []byte(v)
		case []string:
			return texts(v)
		}
		return v
	}
	line := struct {
		Name string `json:"name"`
		Data string `json:"data"`
		Args []any  `json:"args"`
		Want any    `json:"want"`
	}{name, data, []any{}, encoded(want)}
	for _, a := range args {
		line.Args = append(line.Args, encoded(a))
	}
	x.line(line)
	x.counts[name]++
}

// An argument is a value as std's Argument gives it to format_raw.
type argument struct {
	kind              int64
	number, key, text string
}

func (x *phraseExport) format(data, table, locale string, catalogs []string, args ...argument) {
	kinds, numbers, keys, shown := []int64{}, []string{}, []string{}, []string{}
	for _, a := range args {
		kinds = append(kinds, a.kind)
		numbers, keys, shown = append(numbers, a.number), append(keys, a.key), append(shown, a.text)
	}
	got := stdphraseformat.Format(x.data[data], nil, table, locale, catalogs, kinds, numbers, keys, shown)
	x.write("phrase/format.format_raw", data, got, table, locale, catalogs, kinds, numbers, keys, shown)
}

func (x *phraseExport) noun(data, table, locale string) {
	x.write("phrase/format.noun_raw", data, stdphraseformat.Noun(x.data[data], nil, table, locale), table, locale)
}

// A program is the tables load_raw checks a catalog against.
type program struct {
	x       *phraseExport
	name    string
	runtime *stdphraseformat.Runtime
}

func (x *phraseExport) program(phrases, nouns []string) program {
	x.tables++
	name := fmt.Sprintf("tables %d", x.tables)
	x.line(map[string]any{"tables": name, "phrases": texts(phrases), "nouns": texts(nouns)})
	tables := func() ([]string, []string) { return phrases, nouns }
	return program{x, name, stdphraseformat.NewRuntime(tables, nil)}
}

// load writes the case of a catalog, and answers the encoded entries.
func (p program) load(data, text, locale string) string {
	encoded, rejected := stdphraseformat.LoadCatalog(p.x.data[data], p.runtime, text, locale)
	want := []string{encoded}
	for _, r := range rejected {
		p.x.reasons[r.Reason] = true
		want = append(want, r.Key, r.Reason)
	}
	p.x.write("phrase/format.load_raw", data, want, []byte(p.name), text, locale)
	return encoded
}

func oneOf[T any](x *phraseExport, from []T) T { return from[x.rnd.Intn(len(from))] }

// everyParam is a parameter of each kind, by the names the messages use.
var everyParam = []mf2.Param{
	{Name: "count", Kind: mf2.KindInt, Type: "Int", Localize: true},
	{Name: "total", Kind: mf2.KindFloat, Type: "Float", Localize: true},
	{Name: "price", Kind: mf2.KindDecimal, Type: "Decimal", Localize: true},
	{Name: "name", Kind: mf2.KindString, Type: "String", Localize: true},
	{Name: "status", Kind: mf2.KindEnum, Type: "Status", Variants: []string{"Pending", "Shipped", "Zażółć"}},
	{Name: "items", Kind: mf2.KindPhrase, Type: "Phrase", Localize: true},
	{Name: "product", Kind: mf2.KindNoun, Type: "Noun", Localize: true},
	{Name: "people", Kind: mf2.KindList, Type: "List<String>"},
	{Name: "date", Kind: mf2.KindDate, Type: "Date", Localize: true},
	{Name: "time", Kind: mf2.KindTime, Type: "Time", Localize: true},
	{Name: "at", Kind: mf2.KindDateTime, Type: "DateTime", Localize: true},
	{Name: "cost", Kind: mf2.KindMoney, Type: "Money", Localize: true},
	{Name: "item", Kind: mf2.KindOther, Type: "Item"},
}

func phraseTable(name string, params []mf2.Param, source string, texts map[string]string) string {
	return mf2.EncodeTable(mf2.Table{Name: name, Params: params, Source: source, Texts: texts})
}

// tomlText writes a text as a catalog holds one.
func tomlText(s string) string {
	if !strings.Contains(s, "'''") && !strings.HasSuffix(s, "'") {
		return "'''\n" + s + "'''"
	}
	b, _ := json.Marshal(s)
	return string(b)
}

func phraseEntry(name, source, text string) string {
	return fmt.Sprintf("[%s]\nsource = %s\ntext = %s\n", name, tomlText(source), tomlText(text))
}

// checker answers a function that writes the case of a text translated in a
// catalog, for a phrase of params.
func (x *phraseExport) checker(params []mf2.Param) func(text, locale string) {
	p := x.program([]string{phraseTable("shop.all", params, "en", map[string]string{"en": "Source"})}, nil)
	return func(text, locale string) { p.load("full", phraseEntry("shop.all", "Source", text), locale) }
}

// goodMessages have each feature of the syntax.
var goodMessages = []string{
	"", " ", "Hello, world!", "Hello, {$name}!", "{$count :integer} items in your cart",
	"{|3| :number minimumFractionDigits=2}", `Braces \{ and \} and a backslash \\ and \|`,
	"{{  leading space kept}}", "{{}}", " .5 is text", "a | b ' \" ` text",
	".input {$count :integer}\n.match $count\none {{one item}}\nfew {{a}}\nmany {{b}}\n* {{{$count} items}}",
	".local $n = {$count :number select=exact}\n.match $n\n0 {{none}}\n1 {{one}}\n* {{many}}",
	".input {$name :string}\n.input {$status :string}\n.match $name $status\nx Pending {{1}}\n* Shipped {{2}}\n* Zażółć {{3}}\n* Pending {{4}}\n* * {{other}}",
	"Click {#link href=|https://example.com| to=$name}here{/link}{#br/}{ # b @a=1 @c / }{/x:y @z}",
	"{$name @translate=no @x:y=|a b| @z}", "{$count :number @a}", "{|quoted \\| \\\\ \\{ text|}", "{abc}", "{-12.50}", "{1e3 :number}", "{0.5E-2 :number}",
	".local $a = {|x y| :string}\n.local $b = {$a}\n{{{$a}{$b} {$name}}}",
	".local $a={5}.input{$count :integer}{{{$a} {$count}}}",
	"\u200e{\u200f$name\u061c}\u2066 {\u2067$count :integer\u2069 \u2068}",
	"\u3000.input\u3000{$count\u3000:integer}\r\n\t{{x}}",
	".input {$count :integer}\n.match $count |one| {{a}} few {{b}} many {{c}} |1| {{e}} |two words| {{d}} * {{f}}",
	".input {$count :integer} .match $count 1 {{a}} one {{b}} few {{b}} many {{b}} 1.0 {{c}} 1e0 {{d}} * {{e}}",
	"{$product :nomi:noun case=genitive count=$count} {$people :nomi:list}",
	"zażółć {|gęślą jaźń|} {日本 :string} 👩‍👩‍👧 {$name}", "{:string}", "{:number select=exact}", "{$name:string}", "{|a|:string}",
	"{#b}{/b}", "line\nbreak\ttab", "\u0000\u0007 {$name} \u2028\ufeff",
}

// badMessages each break one rule of the syntax.
var badMessages = []string{
	"Hello {$name", "stray } brace", `bad \n escape`, `ends in \`, "{", "{}", "{ }", "{$}", "{$ name}", "{$1}", "{$name $count}", "{$name :}", "{$name :string",
	"{$name |x|}", "{|x|y}", "{|open}", `{|bad \x|}`, `{|open \`, "{012}", "{-}", "{1.}", "{1.x}", "{1e}", "{1e+}", "{1x}", "{+1}", "{.5}", "{-0}", "{-01}", "{00}",
	"{$n :number digits}", "{$n :number digits=}", "{$n :number digits=}x", "{$n :number =2}", "{$n :number a=1b=2}", "{$n :number a=1 1=2}", "{$n :number a = 1 b=$}",
	"{$n :a:}", "{$n :a:b:c}", "{$n :1}", "{$n@a}", "{$n @}", "{$n @a=}", "{$n @a=$b}", "{$n @a :number}", "{$n :number @a b=1}", "{$n @a=|x}",
	"{#}", "{/}", "{#a", "{#a b}", "{#a b=}", "{#a b=1c=2}", "{#a /b}", "{#a / }", "{#a @b /}", "{/a/}", "{# a}", "{#a b=1 @c d=2}", "{#a|x|}", "{#a $b}",
	".", ".x", ".1", ".each $n {{x}}", ".input", ".input $n {{x}}", ".input {|x|} {{a}}", ".input {:string} {{a}}", ".input {$n", ".input {$n} x", ".input {$n}", ".inputs {$n} {{a}}",
	".local", ".local$n = {1} {{a}}", ".local n = {1} {{a}}", ".local $ = {1} {{a}}", ".local $n {1} {{a}}", ".local $n = 1 {{a}}", ".local $n = {} {{a}}", ".local $n =",
	".match", ".match {{a}}", ".match n * {{a}}", ".match$n * {{a}}", ".match $n", ".match $n ", ".match $a$b * * {{a}}", ".match $n {{a}}", ".match $n *", ".match $n * a", ".match $n * {{a", ".match $n * {{a}",
	".match $n one {{x}}\n* {{y}", ".match $n one{{x}} *{{y}}", ".match $a $b one* {{a}} * * {{b}}", ".match $a $b **{{a}}", ".match $n $x {{a}} * {{b}}", ".match $n 01 {{a}} * {{b}}", ".match $n |a {{a}}", ".match $n * {{a}} {{b}}", ".match $n * {{a}} x",
	"{{a", "{{a}", "{{a}} b", "{{a}}{{b}}", "{{a}}.local $x = {1}", "{{a} b}}", "{{ {$x }}", ".local $x = {1} text", ".local $x = {1} {a}", ".local $x = {1} .", "  {{a}} ", "{{\\}}", "{{\\q}}",
	"{$na\u00a0me}", "{$a\u00b7b}", "{$\u00b7b}", "{$\ufffd}", "{$a\ufffd}", "{a\u200eb}", "{$e\u0301}", "{$\u0301}", "{$٣}", "{$a٣}", "{\u200e}",
}

// mutated is text with one or two small changes, most of which break it.
func (x *phraseExport) mutated(text string, pieces []string) string {
	r := []rune(text)
	for range 1 + x.rnd.Intn(2) {
		at := x.rnd.Intn(len(r) + 1)
		end := min(at+1+x.rnd.Intn(3), len(r))
		switch x.rnd.Intn(5) {
		case 0:
			r = append(r[:at:at], r[end:]...)
		case 1:
			r = r[:at]
		case 2:
			r = slices.Concat(r[:at], r[at:end], r[at:])
		default:
			r = slices.Concat(r[:at], []rune(oneOf(x, pieces)), r[at:])
		}
	}
	return string(r)
}

var messagePieces = []string{"{", "}", "{{", "}}", "|", "\\", "$", ":", "@", "#", "/", "=", "*", " ", "\n", ".", "-", "0", "1", "e", "a", "one", ".local $q = {1} ", ".input {$name}", ".match $count ",
	"\u200e", "\u3000", "\u00a0", "é", "{$name}", "{$count :integer}", "case=genitive", "count=$count", "select=ordinal"}

// syntax reads each message and many near it.
func (x *phraseExport) syntax() {
	load := x.checker(everyParam)
	for _, text := range slices.Concat(goodMessages, badMessages) {
		for _, locale := range []string{"pl", "en-GB", "ja"} {
			load(text, locale)
		}
		for range 100 {
			load(x.mutated(text, messagePieces), "pl")
		}
	}
	for _, text := range goodMessages {
		x.formatAll(text, 3)
	}
}

// names reads a name of each character at an edge of the classes a name is
// made of, at the start of one and inside one.
func (x *phraseExport) names() {
	load := x.checker(everyParam)
	class := func(r rune) (out [6]bool) {
		return [6]bool{unicode.IsLetter(r), unicode.IsMark(r), unicode.Is(unicode.So, r), unicode.Is(unicode.Han, r), unicode.Is(unicode.Nd, r), unicode.Is(unicode.Bidi_Control, r)}
	}
	for r := rune(1); r < 0x20000; r++ {
		if (r < 0xd800 || r > 0xdfff) && (r < 0x80 || class(r) != class(r-1) || class(r) != class(r+1)) {
			load("{$"+string(r)+"}", "pl")
			load("{$a"+string(r)+"}", "pl")
		}
	}
}

var everyFunction = strings.Fields("string number integer percent currency date time datetime nomi:noun nomi:gender nomi:list nomi:weekday offset unit money nomi:other")

// checks holds texts to a signature with a parameter of each kind.
func (x *phraseExport) checks() {
	load := x.checker(everyParam)
	operands := []string{"$missing", "|text|", "name", "5", "2.5", "1e2", "|5|", "|+5|", "||"}
	for _, p := range everyParam {
		operands = append(operands, "$"+p.Name)
	}
	options := map[string][]string{
		"select":                 {"plural", "ordinal", "exact", "many"},
		"useGrouping":            {"auto", "always", "never", "min2", "|a b|"},
		"case":                   {"nominative", "genitive", "dative", "x"},
		"count":                  {"$count", "$name", "$missing", "$local", "0", "5", "|+5|", "-1", "x", "1.5", "99999999999999999999"},
		"style":                  {"full", "long", "medium", "short", "tiny"},
		"dateStyle":              {"full", "short", "x"},
		"timeStyle":              {"long", "medium", "x"},
		"weekday":                {"long", "numeric"},
		"era":                    {"narrow", "x"},
		"year":                   {"2-digit", "long"},
		"month":                  {"narrow", "x"},
		"day":                    {"numeric", "x"},
		"hour":                   {"2-digit", "x"},
		"minute":                 {"numeric", "x"},
		"second":                 {"numeric", "x"},
		"hourCycle":              {"h23", "h25"},
		"unknown":                {"1", "$count"},
		"nomi:unknown":           {"1"},
		"minimumIntegerDigits":   {"0", "1", "20", "21", "x", "|+3|", "$count"},
		"minimumFractionDigits":  {"0", "20", "21", "-1", "|5 |"},
		"maximumFractionDigits":  {"0", "2", "99999999999999999999", "$name", "$missing"},
		"fractionalSecondDigits": {"1", "3", "4"},
		"currencyDisplay":        {"symbol", "narrowSymbol", "code", "name", "iso"},
	}
	names := slices.Sorted(maps.Keys(options))
	fitting := map[string]string{"string": "$name", "number": "$price", "integer": "$count", "percent": "$total", "currency": "$cost", "date": "$date", "time": "$at", "datetime": "$at",
		"nomi:noun": "$product", "nomi:gender": "$product", "nomi:list": "$people", "nomi:weekday": "$date"}
	for _, operand := range operands {
		load("{"+operand+"}", "pl")
		load(".local $local = {"+operand+"}\n{{{$local}}}", "pl")
		for _, function := range everyFunction {
			load(fmt.Sprintf("{%s :%s}", operand, function), "pl")
			load(fmt.Sprintf(".local $local = {%s :%s}\n.match $local\none {{a}} few {{b}} many {{c}} * {{{$local}}}", operand, function), "pl")
			if strings.HasPrefix(operand, "$") {
				load(fmt.Sprintf(".input {%s :%s}\n.match %s\n1 {{a}} * {{{%s} {$count}}}", operand, function, operand, operand), "de")
				load(fmt.Sprintf(".input {%s :%s}\n.match %s\n* {{{%s :string}}}", operand, function, operand, operand), "ja")
			}
			name := oneOf(x, names)
			load(fmt.Sprintf("{%s :%s %s=%s}", operand, function, name, oneOf(x, options[name])), "pl")
		}
	}
	for _, function := range everyFunction {
		operand := fitting[function]
		if operand == "" {
			operand = "$name"
		}
		for _, name := range names {
			for _, value := range options[name] {
				for _, locale := range []string{"pl", "en-GB"} {
					load(fmt.Sprintf(".local $local = {3 :integer}\n{{{%s :%s %s=%s}}}", operand, function, name, value), locale)
				}
				load(fmt.Sprintf(".input {%s :%s %s=%s}\n.match %s\none {{a}} * {{b}}", operand, function, name, value, operand), "de")
			}
		}
	}
	// Options of :datetime together, on a value of each of its kinds.
	datetime := strings.Fields("dateStyle=long timeStyle=short weekday=long era=short year=numeric month=long day=2-digit hour=numeric minute=numeric second=numeric fractionalSecondDigits=2 hourCycle=h12")
	for _, operand := range []string{"$date", "$time", "$at"} {
		for _, a := range datetime {
			for _, b := range datetime {
				load(fmt.Sprintf("{%s :datetime %s %s}", operand, a, b), "de")
			}
		}
	}
	for _, text := range []string{
		".input {$count :integer}\n.input {$count :number}\n{{x}}",
		".local $a = {1}\n.local $a = {2}\n{{x}}",
		".local $count = {1 :integer}\n{{x}}",
		".local $a = {:string}\n{{x}}",
		".local $a = {$count :integer}\n.input {$count :integer}\n{{x}}",
		".local $a = {$name :number select=$count}\n.input {$count :integer}\n{{x}}",
		".local $a = {$product :nomi:noun count=$count}\n.input {$count :integer}\n{{x}}",
		".local $a = {$b}\n.local $b = {1}\n{{x}}",
		".local $a = {5}\n{{{$product :nomi:noun count=$a}}}",
		".local $a = {|x|}\n{{{$product :nomi:noun count=$a}}}",
		".match $count\none {{a}}\n* {{b}}",
		".match $missing\n* {{b}}",
		".input {$count}\n.match $count\n* {{b}}",
		".input {$count :integer}\n.match $count\none {{a}}\nother {{b}}",
		".input {$count :integer}\n.match $count\none two {{a}}\n* {{b}}",
		".input {$count :integer}\n.input {$status :string}\n.match $count $status\none {{a}}\n* * {{b}}",
		".input {$count :integer}\n.input {$status :string}\n.match $count $status\none Pending {{a}}\none Pending {{c}}\n* * {{b}}",
		".input {$count :integer}\n.match $count\n* {{a}}\n* {{b}}",
		".input {$count :integer}\n.match $count\n|=*| {{a}} * {{b}}",
		".input {$status :string}\n.match $status\nPending {{a}}\nLost {{b}}\n* {{c}}",
		".input {$status :string}\n.match $status\nPending {{a}}\n* {{c}}",
		".input {$status :string}\n.match $status\n* {{c}}",
		".input {$name :string}\n.match $name\nanything {{a}}\n* {{c}}",
		".input {$date :nomi:weekday}\n.match $date\nmonday {{a}}\n* {{c}}",
		".input {$date :nomi:weekday}\n.match $date\nfunday {{a}}\n* {{c}}",
		".input {$date :nomi:weekday}\n.match $date\nmonday {{a}} tuesday {{a}} wednesday {{a}} thursday {{a}} friday {{a}} saturday {{a}} sunday {{a}}\n* {{{$date}}}",
		".input {$product :nomi:gender}\n.match $product\nfeminine {{a}}\n* {{{$product}}}",
		".input {$product :nomi:gender}\n.match $product\nmale {{a}}\n* {{b}}",
		"{#link to=$missing}x{/link}", "{/link to=$name}", "{$name :string a=$missing}", "{$name :string a=$name}",
		"{:string}", ".input {$count :integer}\n.match $count one {{{:number}}} * {{x}}",
	} {
		for _, locale := range []string{"pl", "de", "en-GB", "ja"} {
			load(text, locale)
		}
	}
	// The declarations of a phrase with a parameter of a type without a name.
	bare := x.checker([]mf2.Param{{Name: "x", Kind: mf2.KindOther}, {Name: "x", Kind: mf2.KindInt, Type: "Int"}})
	bare("{$x}", "pl")
	bare("{$x :integer}", "pl")
}

// languages refuses entries in every locale, for its language's name, plural
// categories, genders and cases.
func (x *phraseExport) languages() {
	load := x.checker(everyParam)
	locales := slices.Concat(x.data["full"].Locales(), phraseLocales, strings.Fields("tlh und zh-Hans-SG no sh iw tl mo en-XA ar-XB not_a_tag x-a i-klingon"))
	for _, locale := range locales {
		for _, declared := range []string{"$count :integer", "$price :number", "$count :number select=ordinal", "$price :percent select=ordinal"} {
			match := ".input {" + declared + "}\n.match " + strings.Fields(declared)[0] + "\n"
			arms := ""
			for _, category := range []string{"zero", "one", "two", "few", "many"} {
				// The arms before the first one missing are there.
				load(match+arms+"* {{x}}", locale)
				load(match+category+" {{x}} * {{x}}", locale)
				arms += category + " {{x}}\n"
			}
		}
		load(".input {$product :nomi:gender}\n.match $product\nx {{x}} * {{x}}", locale)
		load(".input {$product :nomi:gender}\n.match $product\nneuter {{x}} * {{x}}", locale)
		for _, kase := range []string{"nominative", "genitive", "accusative", "x"} {
			load("{$product :nomi:noun case="+kase+"}", locale)
		}
	}
}

const bookForm = ".input {$count :integer}\n.match $count\none {{%s}}\nfew {{%s}}\nmany {{%s}}\n* {{%s}}"

func nounForm(forms ...any) string { return fmt.Sprintf(bookForm, forms...) }

var book = mf2.NounTable{Name: "shop.book", Source: "en",
	Genders: map[string]string{"pl": "feminine", "de": "neuter"},
	Forms: map[string]map[string]string{
		"en": {"nominative": ".input {$count :integer}\n.match $count\none {{book}}\n* {{{$count} books}}"},
		"pl": {
			"nominative": nounForm("książka", "książki", "książek", "książki"),
			"genitive":   nounForm("książki", "{$count} książek", "książek", "książki"),
		},
		"de": {"nominative": ".input {$count :integer}\n.match $count\none {{Buch}}\n* {{Bücher}}", "dative": "Büchern"},
		"ar": {"nominative": "كتاب {$count}"},
	}}

var laptop = mf2.NounTable{Name: "shop.laptop", Source: "en",
	Genders: map[string]string{"pl": "inanimate"},
	Forms: map[string]map[string]string{
		"en": {"nominative": "laptop"},
		"pl": {"nominative": nounForm("laptop", "laptopy", "laptopów", "laptopa")},
	}}

func shopPhrases() []string {
	product := []mf2.Param{{Name: "product", Kind: mf2.KindNoun, Type: "Noun", Localize: true}}
	count := []mf2.Param{{Name: "count", Kind: mf2.KindInt, Type: "Int", Localize: true}}
	return []string{
		phraseTable("shop.sold_out", product, "en", map[string]string{"en": "No {$product :nomi:noun count=2} left.", "pl": "Brak {$product :nomi:noun case=genitive count=5}."}),
		phraseTable("shop.shipped", product, "en", map[string]string{"en": "Your {$product :nomi:noun} has shipped.",
			"pl": ".input {$product :nomi:gender}\n.match $product\nfeminine {{Twoja {$product}}}\ninanimate {{Twój {$product}}}\n* {{Twoja przesyłka}}"}),
		phraseTable("cart.cart_items", count, "en", map[string]string{"en": ".input {$count :integer}\n.match $count\none {{one item}}\n* {{{$count} items}}"}),
		phraseTable("cart.greeting", nil, "en", map[string]string{"en": "Hello", "de": "Hallo"}),
		phraseTable("other.greeting", nil, "en", map[string]string{"en": "Hi & <bye>\u2028"}),
	}
}

func (x *phraseExport) shop() program {
	return x.program(shopPhrases(), []string{mf2.EncodeNoun(book), mf2.EncodeNoun(laptop)})
}

var catalogTexts = []string{
	"", "# only a comment", "\n\n  \t\n",
	"[cart.greeting]\nsource = 'Hello'\ntext = 'Cześć'\n",
	"[cart.greeting]\nsource = \"Hello\"\ntext = \"Cze\\u015B\\U00000107 \\\"\\\\\\\\\\t\\n\\r\\f\\b\"\n",
	"[cart.greeting]\nsource = \"\"\"\nHel\\\n    lo\"\"\"\ntext = \"\"\"a \\  \n\n b \"quotes\" \"\" c\"\"\"\n",
	"[cart.greeting]\r\nsource = '''\r\nHello'''\r\ntext = '''\r\none\r\ntwo'''''\r\n",
	"[ cart.greeting ] # comment\n  source  =  'Hello'  # comment\n\ttext='x'#c",
	"['cart'.\"greeting\"]\n'source' = 'Hello'\n\"text\" = 'x'",
	"[\"cart.greeting\"]\nsource = 'Hello'\ntext = 'x'",
	"[cart . greeting]\nsource = 'Hello'\ntext = 'x'", "[cart. greeting]\n", "[a.b.c]\nsource = 'x'\ntext = 'x'", "[a.]\n", "[.a]\n", "[]\n", "[a", "[a.b", "[[a]]\nx = 'y'\n", "[a.b]]\nsource='x'\n",
	"[greeting]\nsource = 'Hello'\ntext = 'x'", "[cart_items]\nsource = 'x'\ntext = 'x'", "[nothing]\nsource = 'x'", "[book]\nnominative = 'x'", "[cart.nothing]\ntext = 'x'",
	"text = 'outside'\n[cart.greeting]\nsource = 'Hello'\ntext = 'x'\n",
	"[cart.greeting]\nsource = 'Hello'\ntext = 'x'\n[cart.greeting]\nsource = 'Hello'\ntext = 'y'\n[other.greeting]\nsource = 'x'\n",
	"[cart.greeting]\nsource = 'Hello'\nsource = 'Hello'\ntext = 'x'\ntext = 'y'\nz = '1'\nz = '2'",
	"[cart.greeting]\nsource = 'Hello'\ntext = 'x' y", "[cart.greeting]\nsource = 'Hello'\ntext = 5\n", "[cart.greeting]\nsource = 'Hello'\ntext =\n", "[cart.greeting]\nsource = 'Hello'\ntext\n", "[cart.greeting]\nsource = 'Hello'\n= 'x'\n",
	"[cart.greeting]\nsource = 'Hello'\nte xt = 'x'\n", "[cart.greeting]\nsource = 'Hello'\na.b = 'x'\n", "[cart.greeting]\nsource = 'Hello'\ntext = 'open\n[other.greeting]\ntext = 'x'\n", "[cart.greeting]\nsource = \"open\ntext = 'x'\n",
	"[cart.greeting]\nsource = '''open\ntext = 'x'\n", "[cart.greeting]\nsource = \"\"\"open\ntext = 'x'\n", "[cart.greeting]\ntext = \"\\q\"\n", "[cart.greeting]\ntext = \"\\é\"\n", "[cart.greeting]\ntext = \"\\u12\"\n", "[cart.greeting]\ntext = \"\\uD800\"\n",
	"[cart.greeting]\ntext = \"\\uZZZZ\"\n", "[cart.greeting]\ntext = \"\\U00110000\"\n", "[cart.greeting]\ntext = \"\\u+123\"\n", "[cart.greeting]\ntext = \"\\u12é\"\n", "[cart.greeting]\ntext = \"\\u12éé4\"\n", "[cart.greeting]\ntext = \"\\u1", "[cart.greeting]\ntext = \"\\", "[cart.greeting]\ntext = \"a\\\nb\"",
	"[cart.greeting]\ntext = 'x'\n", "[cart.greeting]\nsource = 'Hello'\n", "[cart.greeting]\n", "[cart.greeting]\nsource = 'Hallo'\ntext = 'x'\n", "[cart.greeting]\nsource = '''\nTwo\nlines\n'''\ntext = 'x'\n", "[cart.greeting]\nsource = 'Hello'\nnote = 'x'\ntext = 'x'\n", "[cart.greeting]\nsource = ' Hello'\ntext = ' x'\n",
	"[cart.greeting]\nsource = '{{Hello}}'\ntext = '{{x}}'\n", "[cart.greeting]\nsource = '{$x'\ntext = '.5'\n",
	"[cart.greeting]\nsource = 'Hello'\ntext = '<a> & \u2028 \u2029 \u007f \"quoted\" \\\\ \t'\n", "[cart.greeting]\nsource = 'Hello'\ntext = \"\\b\\f\\u0001\\u001f\\u000B\\r\\n\"\n",
	"[other.greeting]\nsource = 'Hi & <bye>\u2028'\ntext = 'x'\n",
	"\ufeff[cart.greeting]\nsource = 'Hello'\ntext = 'x'\n",
	"[cart.cart_items]\nsource = '''.input {$count :integer} .match $count |one| {{one item}} * {{{ $count } items}}'''\ntext = '{$count}'\n",
	"[cart.cart_items]\nsource = '''.input {$count :integer} .match $count one {{an item}} * {{{$count} items}}'''\ntext = '{$count}'\n",
	"[shop.book]\nsource = '''.input {$count :integer}\n.match $count\none {{book}}\n* {{{$count} books}}'''\ngender = 'feminine'\nnominative = 'książka'\ngenitive = '''{$count} książek'''\n",
	"[shop.laptop]\nsource = 'laptop'\ngender = 'inanimate'\nnominative = 'laptop'\ngenitive = 'laptopa'\n",
	"[shop.laptop]\nsource = 'laptop'\nnominative = 'laptop'\n", "[shop.laptop]\nsource = 'laptop'\ngender = 'male'\nnominative = 'laptop'\n", "[shop.laptop]\nsource = 'laptop'\ngender = ''\nnominative = 'laptop'\n",
	"[shop.laptop]\nsource = 'laptop'\ngender = 'inanimate'\ngenitive = 'laptopa'\n", "[shop.laptop]\nsource = 'laptop'\ngender = 'inanimate'\nnominative = 'laptop'\nother = 'laptopa'\n", "[shop.laptop]\nsource = 'laptop'\ntext = 'laptop'\n",
	"[shop.laptop]\nsource = 'laptop'\ngender = 'neuter'\nnominative = '{$n}'\n", "[shop.laptop]\nsource = 'laptop'\ngender = 'neuter'\nnominative = '{$count'\n", "[shop.laptop]\nsource = 'notebook'\ngender = 'neuter'\nnominative = 'laptop'\n", "[shop.laptop]\ngender = 'neuter'\nnominative = 'laptop'\n",
	"[shop.laptop]\nsource = 'laptop'\ngender = 'neuter'\nnominative = '''.input {$count :integer} .match $count one {{laptop}} * {{laptops}}'''\n",
}

var catalogPieces = []string{"[", "]", "[[", ".", "=", "'", "\"", "'''", "\"\"\"", "\\", "\\u0041", "\\n", "#", "\n", "\r\n", " ", "\t", "[cart.greeting]\n", "[shop.book]\n", "source = 'Hello'\n", "text = 'x'\n", "a", "é", "{", "}", "1"}

// catalogs reads catalogs in each form of TOML they are written in, and many
// near them.
func (x *phraseExport) catalogs() {
	shop := x.shop()
	for _, text := range catalogTexts {
		for _, locale := range []string{"pl", "de", "en-GB"} {
			shop.load("full", text, locale)
		}
		for range 100 {
			shop.load("full", x.mutated(text, catalogPieces), oneOf(x, []string{"pl", "de"}))
		}
	}
	// The locale: the source, one that is not listed, and in a program with
	// other tables or none.
	german := x.program([]string{phraseTable("a.b", nil, "de", map[string]string{"de": "Hallo\nWelt"})}, nil)
	nouns := x.program(nil, []string{mf2.EncodeNoun(laptop)})
	broken := x.program([]string{"not a table", "{}", `{"name":5}`, "[]", ""}, []string{"{", `{"name":"a.b","source":"en","forms":{"en":{}}}`})
	none := x.program(nil, nil)
	for _, p := range []program{shop, german, nouns, broken, none} {
		for _, data := range []string{"full", "listed"} {
			for _, locale := range []string{"en", "de", "pl", "pl-PL", "fr", "pt-PT", "pt", "en-GB", "und", "xx", "en-XA", "bad tag"} {
				for _, text := range []string{"", "[a.b]\nsource = 'Hallo Welt'\ntext = 'x'\n", "[a.b]\nsource = '''Hallo\nWelt'''\ntext = 'x'\n", "[b]\ntext = 'x'\n", catalogTexts[3], catalogTexts[len(catalogTexts)-10], "oops\n[cart.greeting]\n"} {
					p.load(data, text, locale)
				}
			}
		}
	}
}

// agreements loads nouns and phrases that ask each other for forms and arms
// that are and are not there.
func (x *phraseExport) agreements() {
	programs := []program{x.shop(), x.program(shopPhrases(), nil), x.program(shopPhrases()[:1], []string{mf2.EncodeNoun(laptop)}), x.program(shopPhrases()[1:], []string{mf2.EncodeNoun(book)})}
	sources := map[string]string{"shop.book": book.Forms["en"]["nominative"], "shop.laptop": "laptop"}
	asks := []string{"{$product}", "{$product :nomi:noun}", "{$product :nomi:noun case=genitive}", "{$product :nomi:noun case=accusative} {$product :nomi:noun case=dative}",
		"{$product :nomi:noun case=vocative count=3}", ".local $g = {$product :nomi:noun case=accusative}\n{{x}}", "no noun"}
	var saved []string
	for range 3000 {
		var b strings.Builder
		locale := oneOf(x, []string{"pl", "pl", "pl", "pl-PL", "de", "de-AT", "ar", "ja"})
		genders := []string{"feminine", "inanimate", "neuter", "personal"}
		if strings.HasPrefix(locale, "de") {
			genders = []string{"feminine", "masculine", "neuter"}
		}
		for _, name := range []string{"shop.book", "shop.laptop"} {
			if x.rnd.Intn(3) == 0 {
				continue
			}
			fmt.Fprintf(&b, "[%s]\nsource = %s\nnominative = 'n'\n", name, tomlText(sources[name]))
			if locale != "ja" && locale != "ar" || x.rnd.Intn(4) == 0 {
				fmt.Fprintf(&b, "gender = '%s'\n", oneOf(x, genders))
			}
			for _, kase := range []string{"genitive", "accusative", "dative", "vocative"} {
				if x.rnd.Intn(3) > 0 && (kase != "vocative" || x.rnd.Intn(3) == 0) {
					fmt.Fprintf(&b, "%s = '%s {$count}'\n", kase, kase)
				}
			}
		}
		for i, name := range []string{"shop.sold_out", "shop.shipped"} {
			if x.rnd.Intn(3) == 0 {
				continue
			}
			text := oneOf(x, asks)
			if x.rnd.Intn(2) == 0 {
				text = ".input {$product :nomi:gender}\n.match $product\n"
				for _, g := range genders {
					if x.rnd.Intn(3) > 0 {
						text += g + " {{" + oneOf(x, asks[:3]) + "}}\n"
					}
				}
				text += "* {{x}}"
			}
			b.WriteString(phraseEntry(name, []string{"No {$product :nomi:noun count=2} left.", "Your {$product :nomi:noun} has shipped."}[i], text))
		}
		saved = append(saved, oneOf(x, programs).load("full", b.String(), locale))
	}
	// What was accepted, read back while phrases and nouns are written.
	for range 1500 {
		catalogs := []string{oneOf(x, saved), oneOf(x, saved)}
		if x.rnd.Intn(10) == 0 {
			catalogs = append([]string{oneOf(x, []string{"", "not a catalog", "{}", "[]", `{"locale":"pl"}`, `{"locale":"pl","phrases":{"shop.shipped":"{$"}}`, `{"locale":"pl","nouns":{"shop.book":{"forms":{"nominative":"{"}}}}`})}, catalogs...)
		}
		noun := argument{kind: 6, text: mf2.EncodeNoun(oneOf(x, []mf2.NounTable{book, laptop}))}
		x.format("full", oneOf(x, shopPhrases()[:2]), oneOf(x, []string{"pl", "pl-PL", "de", "de-AT", "ja", "ar", "en", "fr"}), catalogs, noun)
	}
}

// valuesOf are arguments of a kind, as std gives them.
func valuesOf(kind mf2.Kind) []argument {
	list := func(kind int64, texts string) (out []argument) {
		for _, s := range strings.Fields(texts) {
			out = append(out, argument{kind: kind, number: s, text: "<" + s + ">"})
		}
		return out
	}
	keyed := func(kind int64, texts string) (out []argument) {
		for _, s := range strings.Fields(texts) {
			out = append(out, argument{kind: kind, key: s, text: "<" + s + ">"})
		}
		return out
	}
	switch kind {
	case mf2.KindInt:
		return list(0, "1 0 2 3 5 11 21 22 100 101 1234 -1 -7 1000000 12345678901234567890")
	case mf2.KindFloat:
		return list(1, "1.0 0.0 0.5 1.5 -2.25 1234.5678 0.0005 1e+21 1.5e-7 100000.0 -0.0 0.1")
	case mf2.KindDecimal:
		return list(2, "1 0 1.0 1.50 -0.05 1234567.891 0.00 -0.00 100 2.5 0.007 99999999999999999999.99")
	case mf2.KindString:
		return append(keyed(3, "x Pending monday one 1 {$name}"), argument{kind: 3}, argument{kind: 3, key: "<b>\u200f\n", text: "ż \u2068"})
	case mf2.KindEnum:
		return keyed(4, "Pending Shipped Zażółć")
	case mf2.KindNoun:
		return []argument{{kind: 6, text: mf2.EncodeNoun(book)}, {kind: 6, text: mf2.EncodeNoun(laptop)}, {kind: 6, text: "not a noun"}, {kind: 6, text: `{"name":"a.b","source":"en","forms":{"en":{"genitive":"x"}}}`}}
	case mf2.KindList:
		return []argument{{kind: 7, number: "0"}, {kind: 7, number: "1", text: "Ana"}, {kind: 7, number: "2", text: "Ana i Ben"}, {kind: 7, number: "12", text: "Ana, Ben…"}}
	case mf2.KindDate:
		return keyed(8, "2026-10-20 2024-02-29 0001-01-01 -0044-03-15 9999-12-31 12026-02-28 2026-10-25 1868-09-08")
	case mf2.KindMoney:
		var out []argument
		for _, currency := range strings.Fields("EUR USD JPY KWD PLN BTC:8 XYZ:0 XTS ABC:2") {
			for _, amount := range strings.Fields("1 0.00 -1234.5 1234567.891 0.12345678") {
				out = append(out, argument{kind: 9, number: amount, key: currency, text: "<" + currency + ">"})
			}
		}
		return out
	case mf2.KindTime:
		return keyed(10, "09:30:00 00:00:00 23:59:59.123456789 12:05:07.5")
	case mf2.KindDateTime:
		return keyed(11, "2026-10-20T09:30:00 2026-10-20T21:30:00+02:00[Europe/Warsaw] 2026-01-05T00:00:00Z[UTC] 2025-12-31T23:05:06.007-05:30[Etc/X] 2026-10-20T12:00:00Z -0044-03-15T06:00:00.25+00:00")
	}
	return []argument{{kind: 5, text: "other text"}, {kind: 5}, {kind: 99, number: "5", key: "5", text: "5"}}
}

// arguments draws an argument for each parameter.
func (x *phraseExport) arguments(params []mf2.Param) (out []argument) {
	for _, p := range params {
		out = append(out, oneOf(x, valuesOf(p.Kind)))
	}
	return out
}

// formatAll writes a message with drawn arguments, as the source and as a
// locale's own text.
func (x *phraseExport) formatAll(text string, times int) {
	for range times {
		for _, locale := range []string{"en", "pl", "ar", "en-XA", "ar-XB", oneOf(x, phraseLocales)} {
			table := phraseTable("shop.all", everyParam, "en", map[string]string{"en": text})
			if x.rnd.Intn(2) == 0 {
				table = phraseTable("shop.all", everyParam, "en", map[string]string{"en": "Source {$name}", locale: text})
			}
			x.format("full", table, locale, nil, x.arguments(everyParam)...)
		}
	}
}

// one is a phrase of one parameter, of a kind, whose text is of a locale.
func one(kind mf2.Kind, text, locale string) string {
	i := slices.IndexFunc(everyParam, func(p mf2.Param) bool { return p.Kind == kind })
	return phraseTable("shop.one", everyParam[i:i+1], "en", map[string]string{"en": text, locale: text})
}

// numbers writes numbers and amounts of money with each option.
func (x *phraseExport) numbers() {
	styles := []string{"", "useGrouping=never", "useGrouping=always", "useGrouping=min2", "useGrouping=auto", "minimumIntegerDigits=4", "minimumFractionDigits=2", "maximumFractionDigits=1", "maximumFractionDigits=0",
		"minimumFractionDigits=4 maximumFractionDigits=2", "maximumFractionDigits=2 minimumFractionDigits=4", "minimumFractionDigits=1 maximumFractionDigits=20 minimumIntegerDigits=2 useGrouping=never"}
	whole := []string{"", "useGrouping=never", "minimumIntegerDigits=9", "select=ordinal useGrouping=min2"}
	for _, locale := range phraseLocales {
		data := oneOf(x, []string{"full", "full", "full", "listed"})
		for _, p := range everyParam[:3] {
			name := "$" + p.Name
			values := valuesOf(p.Kind)
			for _, style := range styles {
				for _, function := range []string{"number", "percent"} {
					for range 3 {
						x.format(data, one(p.Kind, fmt.Sprintf("{%s :%s %s}", name, function, style), locale), locale, nil, oneOf(x, values))
					}
				}
			}
		}
		for _, style := range whole {
			for _, v := range valuesOf(mf2.KindInt) {
				x.format(data, one(mf2.KindInt, "{$count :integer "+style+"}", locale), locale, nil, v)
			}
		}
		for _, literal := range []string{"12345.6789 :number", "1e3 :number", "1.5e-3 :number", "-2E2 :percent", "0.125 :percent", "7 :integer", "|0| :number minimumFractionDigits=2"} {
			x.format(data, phraseTable("a.b", nil, "en", map[string]string{"en": "{" + literal + "}"}), locale, nil)
		}
		for _, display := range []string{"", "currencyDisplay=symbol", "currencyDisplay=narrowSymbol", "currencyDisplay=code", "currencyDisplay=name"} {
			for _, v := range valuesOf(mf2.KindMoney) {
				if x.rnd.Intn(3) == 0 {
					x.format(data, one(mf2.KindMoney, "{$cost :currency "+display+"}", locale), locale, nil, v)
				}
			}
		}
	}
	for _, locale := range []string{"en", "de"} {
		for _, number := range []string{"NaN", "+Inf", "-Inf"} {
			for _, function := range []string{"number useGrouping=never", "percent useGrouping=never", "number maximumFractionDigits=1 useGrouping=never"} {
				x.format("full", one(mf2.KindFloat, "{$total :"+function+"}", locale), locale, nil, argument{kind: 1, number: number, text: number})
			}
		}
	}
}

// dates writes calendar values at each style and by fields.
func (x *phraseExport) dates() {
	requests := []string{"date", "time", "datetime"}
	styles := []string{"full", "long", "medium", "short"}
	for _, a := range styles {
		requests = append(requests, "date style="+a, "time style="+a, "datetime dateStyle="+a, "datetime timeStyle="+a)
		for _, b := range styles {
			requests = append(requests, "datetime dateStyle="+a+" timeStyle="+b)
		}
	}
	fields := [][]string{
		{"weekday=long", "weekday=short", "weekday=narrow"}, {"era=long", "era=short", "era=narrow"}, {"year=numeric", "year=2-digit"},
		{"month=numeric", "month=2-digit", "month=long", "month=short", "month=narrow"}, {"day=numeric", "day=2-digit"},
		{"hour=numeric", "hour=2-digit"}, {"minute=numeric", "minute=2-digit"}, {"second=numeric", "second=2-digit"},
		{"fractionalSecondDigits=1", "fractionalSecondDigits=2", "fractionalSecondDigits=3"}, {"hourCycle=h11", "hourCycle=h12", "hourCycle=h23", "hourCycle=h24"},
	}
	fit := func(request string, kind mf2.Kind) bool {
		return !(kind == mf2.KindTime && strings.HasPrefix(request, "date ")) && !(kind == mf2.KindDate && strings.HasPrefix(request, "time"))
	}
	for _, locale := range phraseLocales {
		for _, p := range everyParam[8:11] {
			values := valuesOf(p.Kind)
			for _, request := range requests {
				if fit(request, p.Kind) {
					x.format("full", one(p.Kind, fmt.Sprintf("{$%s :%s}", p.Name, request), locale), locale, nil, oneOf(x, values))
				}
			}
			for range 40 {
				request := ""
				from, to := 0, len(fields)
				switch p.Kind {
				case mf2.KindDate:
					to = 5
				case mf2.KindTime:
					from = 5
				}
				for _, field := range fields[from:to] {
					if x.rnd.Intn(2) == 0 {
						request += " " + oneOf(x, field)
					}
				}
				x.format("full", one(p.Kind, fmt.Sprintf("{$%s :datetime%s}", p.Name, request), locale), locale, nil, oneOf(x, values))
			}
		}
	}
}

// selections chooses among variants, in every locale by its plural rules.
func (x *phraseExport) selections() {
	arms := "\n0 {{=0}}\n1 {{=1 {%[1]s}}}\n1.50 {{=1.5}}\nzero {{zero}}\none {{one {%[1]s}}}\ntwo {{two}}\nfew {{few}}\nmany {{many}}\n* {{* {%[1]s}}}"
	for _, locale := range slices.Concat(x.data["full"].Locales(), phraseLocales) {
		for _, s := range []struct {
			kind     mf2.Kind
			function string
		}{
			{mf2.KindInt, "integer"}, {mf2.KindInt, "number select=ordinal"}, {mf2.KindDecimal, "number"}, {mf2.KindDecimal, "percent"}, {mf2.KindInt, "number minimumFractionDigits=2"},
			{mf2.KindDecimal, "number select=exact"}, {mf2.KindList, "nomi:list"},
		} {
			i := slices.IndexFunc(everyParam, func(p mf2.Param) bool { return p.Kind == s.kind })
			name := "$" + everyParam[i].Name
			text := fmt.Sprintf(".input {%s :%s}\n.match %s", name, s.function, name) + fmt.Sprintf(arms, name)
			for range 3 {
				x.format("full", one(s.kind, text, locale), locale, nil, oneOf(x, valuesOf(s.kind)))
			}
		}
	}
	// The text's locale is not the reader's, whose rules then may not hold.
	english := fmt.Sprintf(".input {$count :integer}\n.match $count"+arms, "$count")
	for _, reader := range phraseLocales {
		for _, text := range []string{"en", "pt", "pl", "ar", "zh"} {
			for _, v := range valuesOf(mf2.KindInt)[:9] {
				x.format("full", phraseTable("a.b", everyParam[:1], text, map[string]string{text: english}), reader, nil, v)
			}
		}
	}
	// Several selectors, and each other function that selects.
	for _, text := range []string{
		".input {$count :integer}\n.input {$name :string}\n.input {$status :string}\n.match $count $name $status\n1 * Pending {{1}}\none x * {{2}}\n* x Shipped {{3}}\none * * {{4}}\n* Pending * {{5}}\n* * Zażółć {{6}}\n* * * {{7}}",
		".input {$date :nomi:weekday}\n.match $date monday {{1}} tuesday {{2}} wednesday {{3}} thursday {{4}} friday {{5}} saturday {{6}} sunday {{7}} * {{8}}",
		".input {$product :nomi:gender}\n.match $product feminine {{f {$product}}} inanimate {{i {$product :nomi:noun case=genitive count=$count}}} neuter {{n}} * {{* {$product}}}",
		".match $count one {{a}} * {{b}}", ".input {$name :nomi:gender} .match $name x {{a}} * {{b}}", ".input {$cost :currency} .match $cost 1 {{a}} * {{b}}", ".match $missing a {{a}} * {{b}}", ".input {$count :integer} .match $count 99 {{a}}",
		"{$missing} {:string} {$missing :number}", "{$count :nomi:list} {$name :currency} {$people :date} {|a b| :nomi:list}", ".local $a = {$count}\n{{{$a :date} {$a :unknown}}}", ".local $a = {|5|}\n.local $b = {$a :integer}\n{{{$a} {$b} {$b :percent}}}",
		"{$name :number} {$name :integer}", "{$date :string} {$cost :string} {$count :string}|{$people :nomi:list}|{$people}",
	} {
		x.formatAll(text, 12)
	}
	// A table, or a locale, that is wrong.
	for _, table := range []string{"", "not a table", "{}", "[]", "null", `{"name":"a.b","source":"en","texts":{}}`, `{"name":"a.b","source":"en","texts":{"en":"{"}}`, `{"name":"a.b","source":"en","texts":{"en":"x","pl":"{"}}`, `{"name":5}`,
		` { "name" : "a.b" , "extra": [1, -2.5e3, true, false, null, {"a": "\u00e9\ud83d\ude00\n\/"}], "params": null, "source" : "en", "texts": {"en": "\u00e9\ud83d\ude00\"\\"} } `, `{"name":"a.b"} x`} {
		for _, locale := range []string{"en", "pl", "en-XA", "ar-XB", "", "bad tag"} {
			x.format("full", table, locale, nil)
			x.noun("full", table, locale)
		}
	}
}

// nouns writes nouns in every locale, case and count.
func (x *phraseExport) nouns() {
	// Go writes the sign only where the digits are ASCII and in no group.
	for _, locale := range []string{"en", "pl", "de"} {
		table := phraseTable("a.b", everyParam[6:7], "en", map[string]string{"en": "{$product :nomi:noun count=|+3|}"})
		x.format("full", table, locale, nil, argument{kind: 6, text: mf2.EncodeNoun(book)})
	}
	for _, locale := range slices.Concat(phraseLocales, []string{"en-XA", "ar-XB", "pl-PL", "de-AT", "ar-MA", "", "bad tag"}) {
		for _, n := range valuesOf(mf2.KindNoun) {
			for _, data := range []string{"full", "listed"} {
				x.noun(data, n.text, locale)
			}
			for _, options := range []string{"", "case=genitive", "case=dative count=5", "count=$count", "case=genitive count=$count", "count=$price", "count=$missing", "count=1000", "case=$name"} {
				texts := map[string]string{"en": "{$product :nomi:noun " + options + "}|"}
				if x.rnd.Intn(2) == 0 {
					texts["pl"] = "pl {$product :nomi:noun " + options + "}"
				}
				args := x.arguments(everyParam)
				args[6] = n
				x.format("full", phraseTable("a.b", everyParam, "en", texts), locale, nil, args...)
			}
		}
	}
}

var (
	repositoryPhrase = regexp.MustCompile("(?s)\\bphrase\\s+\\w+\\s*\\([^)]*\\)\\s*`([^`]*)`")
	repositoryText   = regexp.MustCompile("(?s)`([^`]+)`|'''(.*?)'''|(\"(?:[^\"\\\\\n]|\\\\.)*\")")
	repositoryParam  = regexp.MustCompile(`\$([\pL_][\pL\pN_]*)(?:\s+:([\w:]+))?`)
	catalogHeader    = regexp.MustCompile(`(?m)^\[(\w+)\]`)
)

// repository reads the messages and the catalogs written in the repository's
// Nomi sources, tests, documents and catalogs, and many near them.
func (x *phraseExport) repository() {
	root, err := filepath.Abs("../..")
	if err != nil {
		x.t.Fatal(err)
	}
	messages, catalogs := map[string]bool{}, map[string]bool{}
	err = filepath.WalkDir(root, func(path string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.IsDir() {
			if name := d.Name(); path != root && (strings.HasPrefix(name, ".") || slices.Contains([]string{"node_modules", "target", "dist", "rust"}, name)) {
				return filepath.SkipDir
			}
			return nil
		}
		ext := filepath.Ext(path)
		if !slices.Contains([]string{".nomi", ".md", ".mdx", ".toml", ".go"}, ext) || path == filepath.Join(root, "internal/stdphraseformat/phraseexport_test.go") {
			return nil
		}
		b, err := os.ReadFile(path)
		if err != nil {
			return err
		}
		source := string(b)
		if ext == ".toml" && strings.Contains(path, "/locales/") {
			// A catalog of the program's is of one file, whose name it has.
			name := strings.TrimSuffix(filepath.Base(path), ".toml")
			catalogs[catalogHeader.ReplaceAllString(source, "["+name+".$1]")] = true
			catalogs[source] = true
		}
		for _, m := range repositoryPhrase.FindAllStringSubmatch(source, -1) {
			messages[m[1]] = true
		}
		for _, m := range repositoryText.FindAllStringSubmatch(source, -1) {
			text := m[1] + m[2]
			if m[3] != "" {
				if text, err = strconv.Unquote(m[3]); err != nil {
					continue
				}
			}
			switch {
			case strings.Contains(text, "]\n") && strings.Contains(text, "source ="):
				catalogs[text] = true
			case strings.Contains(text, "{$") || strings.Contains(text, ".match $") || strings.Contains(text, "{{") && strings.Contains(text, "}}"):
				if len(text) < 3000 {
					messages[text] = true
				}
			}
		}
		return nil
	})
	if err != nil {
		x.t.Fatal(err)
	}
	x.t.Logf("%d messages and %d catalogs in the repository", len(messages), len(catalogs))
	if len(messages) < 200 || len(catalogs) < 20 {
		x.t.Errorf("only %d messages and %d catalogs found in the repository", len(messages), len(catalogs))
	}
	for _, text := range slices.Sorted(maps.Keys(messages)) {
		params := x.inferred(text)
		table := phraseTable("shop.all", params, "en", map[string]string{"en": text})
		p := x.program([]string{table}, nil)
		for _, locale := range []string{"pl", "ar", "de", "ja", "en-GB"} {
			p.load("full", phraseEntry("shop.all", text, text), locale)
		}
		for range 10 {
			p.load("full", phraseEntry("shop.all", text, x.mutated(text, messagePieces)), "pl")
		}
		for _, locale := range []string{"en", "pl", "ar", "en-XA", oneOf(x, phraseLocales)} {
			x.format("full", table, locale, nil, x.arguments(params)...)
			x.format("full", phraseTable("shop.all", params, "en", map[string]string{"en": "x", locale: text}), locale, nil, x.arguments(params)...)
		}
	}
	for _, text := range slices.Sorted(maps.Keys(catalogs)) {
		p := x.declaring(text)
		for _, locale := range []string{"pl", "de", "ar", "ja", "pt", "en-GB"} {
			p.load("full", text, locale)
		}
		for range 30 {
			p.load("full", x.mutated(text, catalogPieces), "pl")
		}
	}
}

// inferred are the parameters a message reads, each of a type that the
// function it is given takes.
func (x *phraseExport) inferred(text string) []mf2.Param {
	kinds := map[string][]int{"integer": {0}, "number": {0, 1, 2}, "percent": {1, 2}, "currency": {11}, "date": {8, 10}, "time": {9, 10}, "datetime": {8, 10}, "nomi:noun": {6}, "nomi:gender": {6}, "nomi:list": {7}, "nomi:weekday": {8}, "string": {3, 4}}
	var out []mf2.Param
	at := map[string]int{}
	for _, m := range repositoryParam.FindAllStringSubmatch(text, -1) {
		name, function := m[1], m[2]
		if strings.Contains(text, ".local $"+name+" ") {
			continue
		}
		i, seen := at[name]
		if !seen {
			i = len(out)
			at[name] = i
			p := everyParam[3]
			if strings.Contains(text, "count=$"+name) {
				p = everyParam[0]
			}
			p.Name = name
			out = append(out, p)
		}
		if of := kinds[function]; of != nil && !strings.Contains(text, "count=$"+name) {
			out[i] = everyParam[oneOf(x, of)]
			out[i].Name = name
		}
	}
	return out
}

// declaring is a program with the phrases and nouns a catalog translates.
func (x *phraseExport) declaring(text string) program {
	file, _ := catalog.ParseQualified(text)
	var phrases, nouns []string
	for _, e := range file.Entries {
		name := e.Name
		if !strings.Contains(name, ".") {
			name = "shop." + name
		}
		if e.Text.Present || len(e.Fields) == 0 {
			phrases = append(phrases, phraseTable(name, x.inferred(e.Source.Text), "en", map[string]string{"en": e.Source.Text}))
		} else {
			nouns = append(nouns, mf2.EncodeNoun(mf2.NounTable{Name: name, Source: "en", Forms: map[string]map[string]string{"en": {"nominative": e.Source.Text}}}))
		}
	}
	return x.program(phrases, nouns)
}
