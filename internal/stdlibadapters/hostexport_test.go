package stdlibadapters

import (
	"bufio"
	"context"
	"crypto/tls"
	"encoding/base64"
	"encoding/json"
	"encoding/xml"
	"fmt"
	"go/build"
	"maps"
	"math"
	"math/big"
	"math/rand"
	"net/http"
	"os"
	"path/filepath"
	"reflect"
	"regexp"
	"runtime"
	"slices"
	"strconv"
	"strings"
	"testing"
	"time"
	"unicode"
	"unicode/utf8"

	"github.com/nomi-language/nomi/hostadapt"
	"github.com/nomi-language/nomi/internal/cldrdata"
	"github.com/nomi-language/nomi/internal/stdlibbindings"
	"github.com/nomi-language/nomi/internal/stdstrings"
	"github.com/nomi-language/nomi/rt"
)

// hostPrefixes is what the functions the Rust engine answers are named
// after: a module of std, or a type of its calendar.
var hostPrefixes = []string{
	"strings", "int", "float", "decimal", "code_points", "bytes", "duration", "angle", "json", "random", "currency",
	"locale", "plural", "collation", "money/format",
	"calendar", "Date", "Time", "NaiveDateTime", "OffsetDateTime", "DateTime", "url/host",
	"iter", "averageable", "testing", "String", "base64", "hex", "path/host", "html/host", "http/host", "csv/host", "xml/host", "toml/host", "mail/host", "hash", "checksum",
	"cipher/host", "key_exchange/host", "passwords/host", "signatures/host", "compress/host",
	"Regex", "dynamic",
}

// hostLeftOut is the functions of hostPrefixes that no case holds to Go's
// though one could, with the reason.
var hostLeftOut = map[string]string{
	"dynamic.Dynamic.hash": "its number is the engine's own",
	"compress/host.encode": "its bytes are the compressor's own",
}

// TestHostExport writes what the host functions of hostPrefixes answer, for
// the Rust engine's to answer the same (rust/nomi-host/tests/cases.rs). It
// runs only when NOMI_HOST_EXPORT names the file to write, an absolute path.
// Each call goes through the adapter the VM calls. It logs each function it
// leaves out, with the reason: it acts outside the machine, or it takes or
// answers a value the cases cannot hold.
//
// The cases of the functions that read a time zone's rules are zoneCases's,
// and so is where their rules come from. Those of the functions that a locale
// is of are localeCases's, of those that take or answer a handle
// handleCases's, of a router, a file's content and a form in parts httpCases's,
// and of cryptography and compression cryptoCases's.
//
// The first line is the locale data the functions read, as an image carries
// it, in hexadecimal: {"locales":"…"}. Every other line is one JSON object:
// the function's name, its arguments, and either what it answers or the text
// of its fault.
//
//	{"name":"int.Int.gcd","args":["i12","i8"],"want":"i4"}
//	{"name":"int.Int.sqrt","args":["i-1"],"fault":"Int.sqrt: negative number -1"}
//
// textOf says how a value is written. The functions come from the binding
// table, by the types they take and answer, so a new one is exported without
// a change here unless it needs arguments of its own (hostArgs). The cases
// come from a fixed seed, so two runs of one toolchain on one machine write
// one file. The results of Float's functions are the machine's: Go's math
// package differs between arm64, which the Rust engine follows, and amd64.
func TestHostExport(t *testing.T) {
	path := os.Getenv("NOMI_HOST_EXPORT")
	if path == "" {
		t.Skip("writes the host functions' answers for the Rust engine; set NOMI_HOST_EXPORT to the file to write")
	}
	table, err := Bind(&hostadapt.Env{})
	if err != nil {
		t.Fatal(err)
	}
	file, err := os.Create(path)
	if err != nil {
		t.Fatal(err)
	}
	defer file.Close()
	out := bufio.NewWriter(file)
	x := &hostExport{t: t, table: table, rnd: rand.New(rand.NewSource(20261227)), enc: json.NewEncoder(out)}
	x.enc.SetEscapeHTML(false)
	rb = newRecordBuilder()

	zones := loadZones(t)
	x.fixed = zoneCases(x, zones)
	bundle := localeBundle()
	data, err := cldrdata.Decode(bundle)
	if err != nil {
		t.Fatal(err)
	}
	x.ctx = cldrdata.WithStore(context.Background(), cldrdata.NewStore(data))
	if err := x.enc.Encode(map[string]string{"locales": fmt.Sprintf("%x", bundle)}); err != nil {
		t.Fatal(err)
	}
	maps.Copy(x.fixed, x.localeCases())
	maps.Copy(x.fixed, x.handleCases())
	maps.Copy(x.fixed, x.httpCases())
	maps.Copy(x.fixed, x.cryptoCases())

	counts := map[string]int{}
	functions := map[string]int{}
	for _, b := range slices.Concat(stdlibbindings.RtFuncs(), stdlibbindings.Funcs()) {
		prefix, _, _ := strings.Cut(b.Name, ".")
		if !slices.Contains(hostPrefixes, prefix) {
			continue
		}
		var kinds []reflect.Type
		reason := ""
		if x.fixed[b.Name] == nil {
			kinds, reason = hostKinds(reflect.TypeOf(b.Fn))
			if !b.Pure {
				reason = "it has an effect"
			}
		}
		if waits := hostLeftOut[b.Name]; waits != "" {
			reason = waits
		}
		if reason != "" {
			t.Logf("left out %s: %s", b.Name, reason)
			continue
		}
		n := 0
		for args := range x.hostArgs(b.Name, kinds) {
			x.write(b.Name, args)
			n++
		}
		if n == 0 {
			t.Errorf("%s has no cases", b.Name)
		}
		counts[prefix] += n
		functions[prefix]++
	}
	if err := out.Flush(); err != nil {
		t.Fatal(err)
	}
	total := 0
	for _, prefix := range slices.Sorted(maps.Keys(counts)) {
		t.Logf("%s: %d cases of %d functions", prefix, counts[prefix], functions[prefix])
		total += counts[prefix]
	}
	t.Logf("left out %d cases of a zone only this machine's database has", zones.leftOut)
	t.Logf("%d cases; check them with NOMI_HOST_CASES=%s cargo test --manifest-path rust/Cargo.toml -p nomi-host", total, path)
}

// TestHostTextTables writes the case mappings, the letters and digits, and
// the names of HTML and XML that the Rust engine's host functions read
// (rust/nomi-host/src/text_tables.rs) to the file NOMI_HOST_TEXT_TABLES
// names, an absolute path. Each row is what internal/stdstrings, Go's unicode
// and encoding/xml packages or rt answers for one code point, or one name of
// Go's html package, whose names are read from its source.
func TestHostTextTables(t *testing.T) {
	path := os.Getenv("NOMI_HOST_TEXT_TABLES")
	if path == "" {
		t.Skip("writes the Rust host functions' case mappings, letters and names; set NOMI_HOST_TEXT_TABLES to the file to write")
	}
	var b strings.Builder
	fmt.Fprintf(&b, `//! Case mappings, the letters and digits, and the names HTML and XML have,
//! written by TestHostTextTables
//! (internal/stdlibadapters/hostexport_test.go). Do not edit:
//! docs/contributing/harnesses.md ("The Rust engine") says how to write them
//! again.
//!
//! The mappings are internal/stdstrings' and Go's unicode package's, of
//! Unicode %s, and the names those of Go's html and encoding/xml packages:
//! %s.
//!
//! Each table is sorted, and a range holds its last code point.
`, unicode.Version, runtime.Version())
	quoted := func(s string) string {
		var b strings.Builder
		for _, r := range s {
			switch {
			case r == '"' || r == '\\':
				b.WriteString("\\" + string(r))
			case r >= ' ' && r < 0x7f:
				b.WriteRune(r)
			default:
				fmt.Fprintf(&b, "\\u{%x}", r)
			}
		}
		return `"` + b.String() + `"`
	}
	table := func(name, typ, doc string, cells []string) {
		fmt.Fprintf(&b, "\n/// %s\npub(crate) static %s: &[%s] = &[", doc, name, typ)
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
	mapped := func(name, doc string, full func(string) string, simple func(rune) rune) {
		var cells []string
		for r := rune(0); r <= unicode.MaxRune; r++ {
			if to := full(string(r)); utf8.ValidRune(r) && to != string(simple(r)) {
				cells = append(cells, fmt.Sprintf("('\\u{%x}', %s)", r, quoted(to)))
			}
		}
		table(name, "(char, &str)", doc, cells)
	}
	lower := func(s string) string { return stdstrings.LowerIn(s, "") }
	upper := func(s string) string { return stdstrings.UpperIn(s, "") }
	title := func(s string) string { return stdstrings.Capitalize(s, "") }
	mapped("FULL_LOWER", "The lower cases that are not `LOWERCASE`'s.", lower, unicode.ToLower)
	mapped("FULL_UPPER", "The upper cases that are not `UPPERCASE`'s.", upper, unicode.ToUpper)
	mapped("FULL_TITLE", "The title cases that are not `UPPERCASE`'s.", title, unicode.ToUpper)
	mapped("FULL_FOLD", "The case foldings that are not `LOWERCASE`'s.", stdstrings.FoldCase, unicode.ToLower)

	where := func(name, doc string, in func(rune) bool) {
		var cells []string
		for r := rune(0); r <= unicode.MaxRune; r++ {
			first := r
			for r <= unicode.MaxRune && in(r) {
				r++
			}
			if r > first {
				cells = append(cells, fmt.Sprintf("(%#x, %#x, ())", first, r-1))
			}
		}
		table(name, "(u32, u32, ())", doc, cells)
	}
	ranges := func(name, doc string, tables ...*unicode.RangeTable) {
		where(name, doc, func(r rune) bool { return unicode.In(r, tables...) })
	}
	ranges("SOFT_DOTTED", "The letters whose dot an accent takes the place of.", unicode.Soft_Dotted)
	ranges("OTHER_CASED", "What has a case and is no letter of that case.", unicode.Other_Lowercase, unicode.Other_Uppercase)
	ranges("LETTERS", "The letters of every script.", unicode.Letter)
	ranges("DIGITS", "The decimal digits of every script.", unicode.Nd)
	ranges("CASE_IGNORABLE", "The marks, format characters and modifiers that a word's case looks past.",
		unicode.Mn, unicode.Me, unicode.Cf, unicode.Lm, unicode.Sk)

	named := func(name string) bool {
		tok, err := xml.NewDecoder(strings.NewReader("<" + name + "/>")).RawToken()
		start, ok := tok.(xml.StartElement)
		return err == nil && ok && start.Name.Local == name
	}
	where("XML_NAME_START", "What begins a name of Go's encoding/xml.", func(r rune) bool { return named(string(r)) })
	where("XML_NAME", "What such a name has after its start.", func(r rune) bool { return named("a" + string(r)) })

	var names []string
	for _, name := range hostEntityNames(t) {
		names = append(names, fmt.Sprintf("(%s, %s)", quoted(name), quoted(rt.HTMLUnescape("&"+name))))
	}
	table("ENTITIES", "(&str, &str)", "HTML's named references, each with its semicolon when it needs one.", names)
	if err := os.WriteFile(path, []byte(b.String()), 0o644); err != nil {
		t.Fatal(err)
	}
}

// hostEntityNames is the names of Go's html package, sorted, and the two its
// table leaves out, which rt.HTMLUnescape reads.
func hostEntityNames(t *testing.T) []string {
	source, err := os.ReadFile(filepath.Join(build.Default.GOROOT, "src/html/entity.go"))
	if err != nil {
		t.Fatal(err)
	}
	names := []string{"nGt;", "nLt;"}
	for _, match := range regexp.MustCompile(`(?m)^\t\t"(\w+;?)": `).FindAllStringSubmatch(string(source), -1) {
		names = append(names, match[1])
	}
	slices.Sort(names)
	if len(names) != 2231 {
		t.Fatalf("Go's html package has %d names, where HTML has 2231", len(names))
	}
	return names
}

type hostExport struct {
	t     *testing.T
	table map[string]hostadapt.Func
	rnd   *rand.Rand
	enc   *json.Encoder
	// fixed is the cases of the functions that have no others: zoneCases's
	// and localeCases's.
	fixed map[string][][]any
	// ctx holds the locale data the functions read, which the file's first
	// line gives.
	ctx context.Context
}

type hostLine struct {
	Name  string   `json:"name"`
	Args  []string `json:"args"`
	Want  string   `json:"want,omitempty"`
	Fault string   `json:"fault,omitempty"`
}

func (x *hostExport) write(name string, args []any) {
	line := hostLine{Name: name, Args: []string{}}
	for _, a := range args {
		line.Args = append(line.Args, x.textOf(a))
	}
	got := classify(func() (rt.Value, error) {
		return x.table[name](rt.NewFrame(x.ctx), hostValues(args))
	})
	switch {
	case got.err != nil || got.panic != "":
		x.t.Fatalf("%s(%s): %v %s", name, strings.Join(line.Args, ", "), got.err, got.panic)
	case got.fault != "":
		line.Fault = got.fault
	default:
		line.Want = x.textOf(got.val)
	}
	if err := x.enc.Encode(line); err != nil {
		x.t.Fatal(err)
	}
}

// textOf is a value's text: a letter for its type, then an Int in base 10, a
// Float as the hexadecimal digits of its bits, a Decimal as mantissa@scale, a
// Byte in base 10, and a String or a Bytes as its octets in hexadecimal. A
// Unit is the letter alone. A record is its type's name, its variant's after
// a "#", and what it holds, a struct's fields with their names. A list is in
// brackets and a Map in braces. A String that is not UTF-8, which the Rust
// engine has none of, is "s?". An argument that is a handle is the call that
// makes it (hostMade), and an answer that is one is its type's name and what
// its function in hostObservers answers.
func (x *hostExport) textOf(v any) string {
	joined := func(items []string) string { return strings.Join(items, ",") }
	switch v := v.(type) {
	case rt.Unit:
		return "u"
	case bool:
		return fmt.Sprintf("t%t", v)
	case int64, *rt.BigInt:
		return "i" + rt.FormatIntValue(v)
	case float64:
		return fmt.Sprintf("f%016x", math.Float64bits(v))
	case rt.Byte:
		return fmt.Sprintf("y%d", v)
	case rt.Decimal:
		return fmt.Sprintf("d%s@%d", v.MantissaOrZero(), v.Scale)
	case string:
		if !utf8.ValidString(v) {
			return "s?"
		}
		return fmt.Sprintf("s%x", hostRegistered.ReplaceAllString(v, ""))
	case rt.Bytes:
		return fmt.Sprintf("b%x", string(v))
	case *rt.List[any]:
		var items []string
		for cell := v; cell != nil; cell = cell.Tail {
			items = append(items, x.textOf(cell.Head))
		}
		return "[" + joined(items) + "]"
	case rt.Map[any, any]:
		var items []string
		for _, e := range rt.MapEntries(v) {
			items = append(items, x.textOf(e.Key)+":"+x.textOf(e.Val))
		}
		return "{" + joined(items) + "}"
	case *rt.Record:
		name := v.Desc.Name
		if v.Desc.Kind == rt.KindEnum {
			name += "#" + v.Variant().Name
		}
		var items []string
		for i, f := range v.Layout().Fields {
			item := x.textOf(v.Field(i))
			if v.Desc.Kind == rt.KindStruct {
				item = f.Name + "=" + item
			}
			items = append(items, item)
		}
		return "r" + name + "(" + joined(items) + ")"
	}
	if m, ok := v.(hostMade); ok {
		var args []string
		for _, a := range m.args {
			args = append(args, x.textOf(a))
		}
		return "c" + m.name + "(" + joined(args) + ")"
	}
	if name := handleType(v); hostObservers[name] != "" {
		return "h" + name + "(" + x.textOf(x.told(hostObservers[name], v)) + ")"
	}
	x.t.Fatalf("no text for a %T", v)
	return ""
}

// hostKinds is the types a host function takes, or why its cases cannot be
// written.
func hostKinds(fn reflect.Type) (kinds []reflect.Type, reason string) {
	for i := range fn.NumOut() {
		if !hostKind(fn.Out(i)) {
			return nil, "it answers a " + fn.Out(i).String()
		}
	}
	for i := range fn.NumIn() {
		if !hostKind(fn.In(i)) {
			return nil, "it takes a " + fn.In(i).String()
		}
		kinds = append(kinds, fn.In(i))
	}
	return kinds, ""
}

var (
	hostInt        = reflect.TypeFor[rt.Int]()
	hostSmallInt   = reflect.TypeFor[int64]()
	hostFloat      = reflect.TypeFor[float64]()
	hostString     = reflect.TypeFor[string]()
	hostByte       = reflect.TypeFor[rt.Byte]()
	hostBytes      = reflect.TypeFor[rt.Bytes]()
	hostDecimal    = reflect.TypeFor[rt.Decimal]()
	hostCodepoint  = reflect.TypeFor[rt.Codepoint]()
	hostRounding   = reflect.TypeFor[rt.RoundingMode]()
	hostNormalForm = reflect.TypeFor[rt.NormalForm]()
	hostBool       = reflect.TypeFor[bool]()
	hostDate       = reflect.TypeFor[rt.Date]()
	hostTime       = reflect.TypeFor[rt.Time]()
	hostNaive      = reflect.TypeFor[rt.NaiveDateTime]()
	hostOffset     = reflect.TypeFor[rt.OffsetDateTime]()
	hostZoned      = reflect.TypeFor[rt.DateTime]()
	hostJson       = reflect.TypeFor[rt.Json]()
	hostAny        = reflect.TypeFor[rt.Value]()
)

// hostKind reports whether a value of type k is made only of the scalars, the
// lists, the tuples, the Options, the Results and the types of std the cases
// can hold.
func hostKind(k reflect.Type) bool {
	switch k {
	case hostInt, hostSmallInt, hostFloat, hostString, hostByte, hostBytes, hostDecimal, hostCodepoint,
		hostRounding, hostNormalForm, hostBool, hostDate, hostTime, hostNaive, hostOffset, hostZoned, hostJson, hostAny,
		reflect.TypeFor[rt.Ordering](), reflect.TypeFor[rt.JsonDecodeError](),
		reflect.TypeFor[rt.CalendarDateResult](), reflect.TypeFor[rt.CalendarTimeResult](),
		reflect.TypeFor[rt.CalendarNaiveResult](), reflect.TypeFor[rt.CalendarOffsetResult](),
		reflect.TypeFor[rt.CalendarZonedResult]():
		return true
	}
	name, _, _ := strings.Cut(k.Name(), "[")
	switch {
	case k.Kind() == reflect.Slice:
		return hostKind(k.Elem())
	case k.Kind() == reflect.Pointer && strings.HasPrefix(k.Elem().Name(), "List["):
		head, _ := k.Elem().FieldByName("Head")
		return hostKind(head.Type)
	case k.Kind() == reflect.Struct && slices.Contains([]string{"", "Option", "Result"}, name):
		for i := range k.NumField() {
			if f := k.Field(i); f.Name != "Tag" && !hostKind(f.Type) {
				return false
			}
		}
		return true
	}
	return false
}

// --- arguments -----------------------------------------------------------

// hostArgs is the argument lists a function is called with: those of
// x.fixed when it has some there. Otherwise they are those of hostCases,
// and then its own when it has some here, and a sample of each parameter's
// values when it has none.
func (x *hostExport) hostArgs(name string, kinds []reflect.Type) func(func([]any) bool) {
	const calls = 400
	own := map[string]func() []any{
		"strings.String.repeat":       func() []any { return []any{x.shortText(), x.pick(x.counts())} },
		"strings.String.slice":        func() []any { return []any{x.text(), x.index(), x.index()} },
		"strings.String.wrap":         func() []any { return []any{x.text(), x.pick(hostWidths)} },
		"int.Int.pow":                 func() []any { return x.power() },
		"int.Int.wrap_signed":         func() []any { return []any{x.int(), x.pick(hostWidths)} },
		"int.int_to_digits":           func() []any { return []any{x.int(), x.pick(hostBases)} },
		"int.int_from_digits":         x.digits,
		"float.float_round":           func() []any { return []any{x.float(), x.scale(), x.rounding()} },
		"float.Float.to_decimal":      func() []any { return []any{x.float(), x.scale(), x.rounding()} },
		"float.Float.pow":             x.floatPower,
		"decimal.Decimal.divide":      func() []any { return []any{x.decimal(), x.decimal(), x.scale(), x.rounding()} },
		"decimal.Decimal.round":       func() []any { return []any{x.decimal(), x.scale(), x.rounding()} },
		"decimal.Decimal.round_exact": func() []any { return []any{x.decimal(), x.scale()} },
		"decimal.Decimal.sqrt":        func() []any { return []any{x.decimal(), x.scale(), x.rounding()} },
		"decimal.Decimal.sqrt_exact":  func() []any { return []any{x.square(), x.scale()} },
		"decimal.Decimal.pow":         func() []any { return []any{x.decimal(), x.pick(hostPowers)} },
		"bytes.Bytes.fill":            func() []any { return []any{x.pick(x.counts()), rt.Byte(x.rnd.Intn(256))} },
		"strings.String.to_int":       func() []any { return []any{x.number()} },
		"strings.String.to_float":     func() []any { return []any{x.number()} },
		"strings.String.to_decimal":   func() []any { return []any{x.number()} },

		"duration.render_nanos": func() []any { return []any{x.span()} },

		"json.Json.decode": func() []any { return []any{x.jsonText()} },
		"json.Json.encode": func() []any { return []any{x.json(4)} },

		"random.between_state": x.drawn,

		"calendar.date_new_raw":              func() []any { return []any{x.year(), x.near(1, 12), x.near(1, 31)} },
		"calendar.naive_new_exact_raw":       x.moment,
		"calendar.date_parse_raw":            func() []any { return []any{x.mangled(x.told("Date.to_string", x.date()))} },
		"calendar.time_parse_raw":            func() []any { return []any{x.mangled(x.told("Time.to_string", x.time()))} },
		"calendar.naive_parse_raw":           func() []any { return []any{x.mangled(x.told("NaiveDateTime.to_string", x.naive()))} },
		"calendar.offset_parse_raw":          func() []any { return []any{x.mangled(x.told("OffsetDateTime.to_string", x.offset()))} },
		"calendar.time_add_nanos":            func() []any { return []any{x.time(), x.span()} },
		"calendar.naive_add_nanos":           func() []any { return []any{x.naive(), x.span()} },
		"calendar.offset_add_nanos":          func() []any { return []any{x.offset(), x.span()} },
		"calendar.offset_with_offset_raw":    func() []any { return []any{x.naive(), x.zoneOffset()} },
		"calendar.offset_from_instant_nanos": func() []any { return []any{x.instant(), x.zoneOffset()} },
		"calendar.pattern_check":             func() []any { return x.anyPattern() },
		"calendar.fields_check":              func() []any { return x.anyPattern() },
		"calendar.civil_format_pattern":      func() []any { return x.written(x.pattern(2)) },
		"calendar.date_parse_pattern":        func() []any { return x.toRead(0) },
		"calendar.time_parse_pattern":        func() []any { return x.toRead(1) },
		"calendar.naive_parse_pattern":       func() []any { return x.toRead(2) },

		"url/host.unescape_query":         func() []any { return []any{x.from(hostURLPieces, 8)} },
		"url/host.unescape_path_segment":  func() []any { return []any{x.from(hostURLPieces, 8)} },
		"url/host.parse_parts":            func() []any { return []any{x.url(), x.rnd.Intn(3) == 0} },
		"url/host.query_pairs":            func() []any { return []any{x.from(hostURLPieces, 12)} },
		"url/host.query_error":            func() []any { return []any{x.from(hostURLPieces, 12)} },
		"url/host.resolve_parts":          func() []any { return []any{x.parts(), x.parts()} },
		"url/host.join_path_parts":        func() []any { return []any{x.parts(), x.segments()} },
		"url/host.format_parts":           func() []any { return []any{x.parts()} },
		"url/host.redacted_parts":         func() []any { return []any{x.parts()} },
		"url/host.escaped_path_parts":     func() []any { return []any{x.parts()} },
		"url/host.escaped_fragment_parts": func() []any { return []any{x.parts()} },
		"url/host.request_uri_parts":      func() []any { return []any{x.parts()} },
		"url/host.hostname_parts":         func() []any { return []any{x.parts()} },
		"url/host.port_parts":             func() []any { return []any{x.parts()} },

		"String.capitalize":    func() []any { return []any{x.cased()} },
		"String.capitalize_in": func() []any { return []any{x.cased(), loc(x.pick(hostLocales).(string))} },
		"String.lowercase_in":  func() []any { return []any{x.cased(), loc(x.pick(hostLocales).(string))} },
		"String.uppercase_in":  func() []any { return []any{x.cased(), loc(x.pick(hostLocales).(string))} },
		"String.snake_case":    func() []any { return []any{x.from(hostWordPieces, 8)} },
		"String.kebab_case":    func() []any { return []any{x.from(hostWordPieces, 8)} },
		"String.pascal_case":   func() []any { return []any{x.from(hostWordPieces, 8)} },
		"String.camel_case":    func() []any { return []any{x.from(hostWordPieces, 8)} },

		"base64.decode":           func() []any { return []any{x.encoded("base64.standard")} },
		"base64.decode_bytes":     func() []any { return []any{rt.Bytes(x.encoded("base64.standard"))} },
		"base64.decode_url":       func() []any { return []any{x.encoded("base64.url_safe")} },
		"base64.decode_url_bytes": func() []any { return []any{rt.Bytes(x.encoded("base64.url_safe"))} },
		"hex.decode":              func() []any { return []any{x.encoded("hex.encode")} },
		"hex.decode_bytes":        func() []any { return []any{rt.Bytes(x.encoded("hex.encode"))} },

		"path/host.clean": func() []any { return []any{x.from(hostPathPieces, 9)} },
		"path/host.base":  func() []any { return []any{x.from(hostPathPieces, 9)} },
		"path/host.dir":   func() []any { return []any{x.from(hostPathPieces, 9)} },
		"path/host.join":  func() []any { return []any{x.texts(hostPathPieces, 5, 3)} },

		"html/host.filter_url":          func() []any { return []any{x.link()} },
		"html/host.escape_url_path":     func() []any { return []any{x.from(hostURLPieces, 8)} },
		"html/host.unescape_references": func() []any { return []any{x.from(hostHTMLPieces, 8)} },
		"html/host.named_reference":     func() []any { return []any{x.from(hostHTMLPieces, 2)} },

		"http/host.canonical_key":       func() []any { return []any{x.headerName()} },
		"http/host.headers_wire":        func() []any { return []any{x.headers(5), x.texts(hostHeaderPieces, 3, 2)} },
		"http/host.basic_auth":          func() []any { return []any{x.basicAuth()} },
		"http/host.add_cookie":          func() []any { return []any{x.from(hostCookiePieces, 2), x.cookie()} },
		"http/host.cookie_text":         func() []any { return []any{x.cookie()} },
		"http/host.cookie_valid":        func() []any { return []any{x.cookie()} },
		"http/host.parse_cookie":        func() []any { return []any{x.from(hostCookiePieces, 10)} },
		"http/host.parse_set_cookie":    func() []any { return []any{x.setCookie()} },
		"http/host.cross_origin_check":  x.crossOrigin,
		"http/host.cipher_suite_name":   func() []any { return []any{int64(x.rnd.Intn(1 << 17))} },
		"http/host.split_host_port":     func() []any { return []any{x.from(hostAddressPieces, 6)} },
		"http/host.join_host_port":      func() []any { return []any{x.from(hostAddressPieces, 4), x.from(hostAddressPieces, 1)} },
		"http/host.ws_valid_key?":       func() []any { return []any{x.encoded("base64.standard")} },
		"http/host.ws_deflate_response": func() []any { return []any{x.texts(hostExtensionPieces, 3, 8)} },
		"http/host.encode_multipart":    func() []any { return []any{x.formParts()} },
		"http/host.file_content_disposition": func() []any {
			return []any{x.from(hostHeaderPieces, 4), x.from(hostHeaderPieces, 4)}
		},
		"http/host.detect_content_type": func() []any { return []any{x.body()} },
		"http/host.check_pattern":       func() []any { return []any{x.from(hostPatternPieces, 9)} },
		"http/host.answer_redirect":     x.redirect,
		"http/host.format_time":         func() []any { return []any{x.instant()} },
		"http/host.parse_time":          func() []any { return []any{x.httpDate(hostDateLayouts)} },
		"http/host.parse_http_version":  func() []any { return []any{x.mangled("HTTP/" + fmt.Sprintf("%d.%d", x.rnd.Intn(11), x.rnd.Intn(11)))} },

		"csv/host.decode": func() []any { return x.csv() },
		"csv/host.encode": func() []any {
			return []any{x.texts(hostCSVPieces, 5, 4), x.csvDelimiter(), x.rnd.Intn(2) == 0}
		},
		"xml/host.decode":           func() []any { return []any{x.xml(), x.rnd.Intn(2) == 0} },
		"xml/host.escape_text":      func() []any { return []any{x.from(hostXMLText, 8)} },
		"xml/host.escape_attribute": func() []any { return []any{x.from(hostXMLText, 8)} },
		"xml/host.name?":            func() []any { return []any{x.from(hostXMLNames, 3)} },

		"toml/host.check":  func() []any { statics, _ := x.tomlLiteral(); return []any{statics} },
		"toml/host.build":  func() []any { statics, slots := x.tomlLiteral(); return []any{statics, slots} },
		"toml/host.decode": func() []any { return []any{x.toml()} },
		"toml/host.quote":  func() []any { return []any{x.from(hostTOMLText, 6)} },

		"mail/host.quoted_printable": func() []any { return []any{x.from(hostMailPieces, 60)} },
		"mail/host.date":             func() []any { return []any{x.instant()} },

		"hash.digest_by":       func() []any { return []any{x.algorithm(), x.longBlob()} },
		"hash.hmac_by":         func() []any { return []any{x.algorithm(), x.longBlob(), x.longBlob()} },
		"hash.hkdf_extract_by": func() []any { return []any{x.algorithm(), x.longBlob(), x.longBlob()} },
		"hash.hkdf_expand_by": func() []any {
			return []any{x.algorithm(), x.longBlob(), x.blob(), x.pick(hostKeyLengths)}
		},
		"hash.hkdf_by": func() []any {
			return []any{x.algorithm(), x.longBlob(), x.blob(), x.blob(), x.pick(hostKeyLengths)}
		},
		"hash.pbkdf2_sha256": func() []any {
			return []any{x.longBlob(), x.blob(), int64(1 + x.rnd.Intn(8)), int64(1 + x.rnd.Intn(100))}
		},
		"checksum.crc32_update":      func() []any { return []any{x.int(), x.longBlob()} },
		"checksum.adler32_update":    func() []any { return []any{x.int(), x.longBlob()} },
		"checksum.crc32c_update":     func() []any { return []any{x.int(), x.longBlob()} },
		"checksum.crc64_iso_update":  func() []any { return []any{x.int(), x.longBlob()} },
		"checksum.crc64_ecma_update": func() []any { return []any{x.int(), x.longBlob()} },
		"checksum.fnv1a_32_update":   func() []any { return []any{x.int(), x.longBlob()} },
		"checksum.fnv1a_64_update":   func() []any { return []any{x.int(), x.longBlob()} },
		"hash.shake128":              func() []any { return []any{x.longBlob(), x.pick(hostShakeLengths)} },
		"hash.shake256":              func() []any { return []any{x.longBlob(), x.pick(hostShakeLengths)} },
	}
	// What a function with its own algorithm here and there needs beyond a
	// sample: every code point, and more Floats.
	perCodepoint := strings.HasPrefix(name, "code_points.") || slices.Contains([]string{
		"strings.String.uppercase", "strings.String.lowercase", "strings.String.word_segments",
		"strings.String.sentences", "strings.String.display_width", "strings.String.wrap",
		"strings.String.normalize", "String.capitalize", "String.fold_case", "String.lowercase_in", "String.uppercase_in",
	}, name)
	n := calls
	switch {
	case (strings.HasPrefix(name, "float.Float.") || strings.HasPrefix(name, "angle.")) && len(kinds) > 0:
		n = 12000
	case perCodepoint || len(kinds) > 1 || own[name] != nil:
		n = 3000
	}
	return func(yield func([]any) bool) {
		if cases := x.fixed[name]; cases != nil {
			for _, args := range cases {
				if !yield(args) {
					return
				}
			}
			return
		}
		if len(kinds) == 0 {
			yield(nil)
			return
		}
		for _, args := range hostCases[name] {
			if !yield(args) {
				return
			}
		}
		var made [][]any
		switch {
		case strings.HasPrefix(name, "html/host."):
			made = hostEntityCases(x.t, name)
		case name == "csv/host.decode":
			made = hostCSVEdges()
		case name == "xml/host.decode":
			made = hostXMLEdges()
		case slices.Contains([]string{"toml/host.check", "toml/host.build", "toml/host.decode"}, name):
			made = hostTOMLEdges(name)
		}
		for _, args := range made {
			if !yield(args) {
				return
			}
		}
		if own[name] == nil {
			for _, args := range x.edges(kinds) {
				if !yield(args) {
					return
				}
			}
		}
		for range n {
			var args []any
			if gen := own[name]; gen != nil {
				args = gen()
			} else {
				args = x.sample(kinds)
			}
			if !yield(args) {
				return
			}
		}
		if perCodepoint {
			x.everyCodepoint(name, yield)
		}
	}
}

// edges is each edge of a one-parameter function's type, and every pair of
// edges of a function of two of one type.
func (x *hostExport) edges(kinds []reflect.Type) [][]any {
	var out [][]any
	first := x.edgesOf(kinds[0])
	switch {
	case len(kinds) == 1:
		for _, a := range first {
			out = append(out, []any{a})
		}
	case len(kinds) == 2 && kinds[0] == kinds[1]:
		for _, a := range first {
			for _, b := range first {
				out = append(out, []any{a, b})
			}
		}
	}
	return out
}

func (x *hostExport) edgesOf(kind reflect.Type) []any {
	switch kind {
	case hostInt, hostSmallInt:
		return hostInts
	case hostFloat:
		return hostFloats
	case hostString:
		return hostStrings
	case hostBytes:
		return hostBlobs
	}
	return nil
}

func (x *hostExport) sample(kinds []reflect.Type) []any {
	var args []any
	for _, kind := range kinds {
		args = append(args, x.of(kind, args))
	}
	return args
}

// of is a value of a parameter's type. before is the arguments before it,
// which a text or a blob repeats part of often enough to be found in them.
func (x *hostExport) of(kind reflect.Type, before []any) any {
	switch kind {
	case hostInt, hostSmallInt:
		if len(before) > 0 {
			if _, blob := before[0].(rt.Bytes); blob {
				return x.index()
			}
		}
		return x.int()
	case hostFloat:
		return x.float()
	case hostString:
		if len(before) > 0 {
			if s, ok := before[0].(string); ok {
				return x.around(s)
			}
		}
		return x.text()
	case hostByte:
		return rt.Byte(x.pick([]any{0, 10, 97, 98, 128, 255, x.rnd.Intn(256)}).(int))
	case hostBytes:
		if len(before) > 0 {
			return x.partOf(before[0].(rt.Bytes))
		}
		return x.blob()
	case hostDecimal:
		return x.decimal()
	case hostCodepoint:
		return hCodepoint(int64(x.rune()))
	case hostRounding:
		return x.rounding()
	case hostNormalForm:
		return hVariant("strings.NormalForm", []string{"NFC", "NFD", "NFKC", "NFKD"}[x.rnd.Intn(4)], nil)
	}
	switch kind {
	case hostBool:
		return x.rnd.Intn(2) == 0
	case hostDate:
		return x.date()
	case hostTime:
		return x.time()
	case hostNaive:
		return x.naive()
	case hostOffset:
		return x.offset()
	case hostZoned:
		return rb.Struct("calendar.DateTime", "instant_nanos", x.instant(), "zone", "America/New_York")
	case hostJson:
		return x.json(4)
	case hostAny:
		return x.of([]reflect.Type{hostInt, hostString, hostBool}[x.rnd.Intn(3)], nil)
	}
	head, _ := kind.Elem().FieldByName("Head")
	items := make([]any, x.rnd.Intn(8))
	for i := range items {
		items[i] = x.of(head.Type, nil)
	}
	return rtList(items...)
}

func (x *hostExport) pick(from []any) any { return from[x.rnd.Intn(len(from))] }

func (x *hostExport) rounding() any {
	modes := []string{"Up", "Down", "Ceiling", "Floor", "HalfUp", "HalfDown", "HalfEven"}
	return hVariant("decimal.RoundingMode", modes[x.rnd.Intn(len(modes))], nil)
}

// Ints.

var hostInts = []any{
	int64(0), int64(1), int64(-1), int64(2), int64(7), int64(255), int64(256), int64(-128), int64(math.MaxInt32), int64(math.MinInt32),
	int64(1 << 32), int64(0xD7FF), int64(0xD800), int64(0xE000), int64(0x10FFFF), int64(0x110000), int64(math.MaxInt64), int64(math.MinInt64),
	hBig("9223372036854775808"), hBig("18446744073709551615"), hBig("18446744073709551616"), hBig("-9223372036854775809"),
	hBig("1267650600228229401496703205376"), hBig("-1267650600228229401496703205377"),
}

var hostWidths = []any{int64(-1), int64(0), int64(1), int64(2), int64(5), int64(8), int64(10), int64(20), int64(31), int64(32), int64(63), int64(64), int64(65), int64(80), hBig("18446744073709551616")}

var hostBases = []any{int64(-2), int64(1), int64(2), int64(3), int64(10), int64(16), int64(36), int64(math.MaxInt64), hBig("18446744073709551616")}

var hostPowers = []any{int64(-1), int64(0), int64(1), int64(2), int64(3), int64(7), int64(math.MaxInt64), hBig("18446744073709551616"), hBig("18446744073709551617")}

// counts is how many copies to make: a few, and more than memory holds.
func (x *hostExport) counts() []any {
	return []any{int64(0), int64(1), int64(2), int64(3), int64(x.rnd.Intn(40)), int64(1<<31 + 1), hBig("18446744073709551616")}
}

func (x *hostExport) int() any {
	switch x.rnd.Intn(4) {
	case 0:
		return x.pick(hostInts)
	case 1:
		return int64(x.rnd.Intn(400) - 200)
	case 2:
		return int64(x.rnd.Uint64()) >> x.rnd.Intn(63)
	}
	n := new(big.Int).Rand(x.rnd, new(big.Int).Lsh(big.NewInt(1), uint(1+x.rnd.Intn(200))))
	if x.rnd.Intn(2) == 0 {
		n.Neg(n)
	}
	return rt.IntFromBig(n)
}

// index is a position in or near a short sequence.
func (x *hostExport) index() any {
	if x.rnd.Intn(12) == 0 {
		return x.pick(hostInts)
	}
	return int64(x.rnd.Intn(16) - 2)
}

func (x *hostExport) power() []any {
	base := x.int()
	if x.rnd.Intn(4) == 0 {
		return []any{x.pick([]any{int64(0), int64(1), int64(-1), int64(2), int64(-3)}), x.pick(hostPowers)}
	}
	return []any{base, int64(x.rnd.Intn(30) - 2)}
}

func (x *hostExport) digits() []any {
	base := x.pick(hostBases)
	items := make([]any, x.rnd.Intn(30))
	for i := range items {
		items[i] = int64(x.rnd.Intn(3))
		if x.rnd.Intn(40) == 0 {
			items[i] = x.int()
		}
	}
	return []any{rtList(items...), base}
}

// Decimals.

func (x *hostExport) decimal() any {
	n := new(big.Int).Rand(x.rnd, new(big.Int).Lsh(big.NewInt(1), uint(1+x.rnd.Intn(130))))
	for range x.rnd.Intn(4) {
		n.Mul(n, big.NewInt(10))
	}
	if x.rnd.Intn(2) == 0 {
		n.Neg(n)
	}
	return rt.Decimal{Mantissa: n, Scale: int32(x.rnd.Intn(40) - 10)}
}

// square is often a number with an exact root.
func (x *hostExport) square() any {
	d := x.decimal().(rt.Decimal)
	if x.rnd.Intn(4) > 0 {
		d = rt.Decimal{Mantissa: new(big.Int).Mul(d.Mantissa, d.Mantissa), Scale: 2 * d.Scale}
	}
	return d
}

func (x *hostExport) scale() any {
	if x.rnd.Intn(20) == 0 {
		return x.pick([]any{int64(math.MaxInt32 + 1), int64(math.MinInt32 - 1), hBig("18446744073709551616")})
	}
	return int64(x.rnd.Intn(50) - 20)
}

// Floats.

var hostFloats = func() []any {
	var out []any
	for _, f := range []float64{
		0, 1, 0.5, 1.5, 2, 2.5, 3, 10, 100, 1000, 0.1, 1e-4, 1e-5, 1e15 + 0.5, 1e21, 1e22, 1e100, 1e308, 1 << 52, 1 << 53, 1<<53 + 2, 1 << 62, 1 << 63, 1 << 64,
		math.MaxFloat64, math.SmallestNonzeroFloat64, 0x1p-1022, 0x1p-1023, 0x1p-28, 0x1p-29, 0x1p-1074, math.MaxFloat32, 1e39, 1e-46,
		math.Pi, math.E, math.Sqrt2, math.Sqrt2 / 2, math.Ln2, 709.782712893384, 709.7827128933841, 744.7, 744.8, 745, 745.1332191019411, 745.2, 1000, 1e300,
		math.Pi / 4, math.Pi / 2, 3 * math.Pi / 4, 2 * math.Pi, 0.66, 2.414213562373095, 0.7, 1 << 29, 1e10, 1e19,
		math.Inf(1),
	} {
		out = append(out, f, -f)
		if !math.IsInf(f, 0) {
			out = append(out, math.Nextafter(f, math.Inf(1)), math.Nextafter(f, math.Inf(-1)))
		}
	}
	return append(out, math.Copysign(0, -1), math.NaN())
}()

func (x *hostExport) float() any {
	sign := float64(1 - 2*x.rnd.Intn(2))
	switch x.rnd.Intn(6) {
	case 0:
		return x.pick(hostFloats)
	case 1: // any bits, but one NaN
		if f := math.Float64frombits(x.rnd.Uint64()); !math.IsNaN(f) {
			return f
		}
		return math.NaN()
	case 2:
		return sign * 750 * x.rnd.Float64()
	case 3:
		return sign * math.Exp((x.rnd.Float64()-0.5)*80)
	case 4:
		return sign * float64(x.rnd.Intn(20000)) / 8
	}
	return 0.5 + x.rnd.Float64()
}

// floatPower is mostly a power that is neither 0 nor infinite.
func (x *hostExport) floatPower() []any {
	base := x.float()
	switch x.rnd.Intn(4) {
	case 0:
		return []any{base, x.float()}
	case 1:
		return []any{base, float64(x.rnd.Intn(80) - 40)}
	case 2:
		return []any{base, float64(x.rnd.Intn(81)-40) / 4}
	}
	return []any{math.Abs(base.(float64)), (x.rnd.Float64() - 0.5) * 40}
}

// Texts. The pieces of one set meet each other often.

var hostPieces = [][]string{
	{"a", "b", "ab", " ", "a", "b"},
	{"a", "\n", "\r", "\r\n", "\u0085", "\u2028", "\u2029", "\v", "\f", " ", "\t"},
	{"Hello", "world", "can't", "don't", "e.g.", "U.S.", "3.14", "1,000", "$5", "50%", "(", ")", "\"", "'", "’", "“", "”", ".", "?", "!", "...", ",", ";", ":", "-", "—", "/", "http://", " ", " ", " ", "  ", "_"},
	{"Mr", ".", ".", " ", " ", "a", "A", "1", ")", "\"", "!", "?", "。", "\n", "\r", ",", "\u0300", "\u00ad", "\ufffd", "ª", "ǅ", "漢"},
	{"é", "e\u0301", "ß", "ŉ", "ǅ", "ﬁ", "İ", "ı", "Σ", "ς", "K", "Å", "ᾳ", "ᾼ", "Ⅷ", "ⓐ", "𐐀", "𐐨", "ꭰ", "ა", "Ა"},
	{"\u0301", "\u0323", "\u0308", "\u0344", "\u0345", "\u0f71", "\u0f72", "\u0f73", "\u0f74", "\u3099", "\u309a", "a", "o", "ộ", "ớ", "\u034f", "\u1099", "\U00011099", "\U000110ba", "\u00a0", "\u212b", "\ufb2c", "\u1e9b\u0323"},
	{"ᄀ", "가", "각", "\u1161", "\u11a8", "\u11a7", "\u1100", "\u1112", "\u1113", "\u1175", "\u1176", "힣", "ㄱ", "ﾡ", "ￂ", "㈎", "㈝", "a", "\u0301"},
	{"カ", "ガ", "ｶ", "ﾞ", "ﾟ", "ひ", "漢", "字", "、", "。", "「", "」", "（", "）", "ー", "ぁ", "ァ", "々", "！", "％", "￥", "Ａ", "１", " "},
	{"א", "ב", "ש\u05c1", "\"", "'", "״", "׳", "a", "1", ".", "-", " ", "/", "־"},
	{"\U0001F600", "\U0001F44D", "\U0001F3FD", "\u200d", "\u2764", "\ufe0f", "\ufe0e", "\U0001F469", "\U0001F4BB", "\u00a9", "1", "\u20e3", "\U0001F1EB", "\U0001F1F7", "\U0001F1E9", "\U0001FC00", "\U0001F02C", " ", "a", "\u261d", "\U0001F466"},
	{"\U0001F44D", "\U0001F3FD", "\U0001F44D\U0001F3FD", "\U0001FC00", ".", ",", "!", ")", "a", "1", " ", "\u0301", "-"},
	{"\u200b", "\u2060", "\ufeff", "\u00a0", "\u202f", "\u2010", "\u2011", "\u00ad", "\u2014", "\u2e3a", "\u2e3b", "\u2024", "\u2025", "\ufffc", "a", " ", "b", "\u200d", "\u0300"},
	{"$", "€", "%", "°", "1", "2", ".", ",", "/", "-", "(", ")", "[", "]", "+", "#", "a", " ", "§", "№", "℃", "\u0300"},
	{"ก", "า", "\u0e31", "\u0e48", "ခ", "\u102b", "\u103b", "ᦀ", "क", "\u094d", "ष", "\u093f", "অ", "\u0bbe", "؟", "ع", "\u0600", "١", " "},
	{"\x00", "\x1b", "\x7f", "\ue000", "\ufdd0", "\uffff", "\U0010ffff", "\u0378", "\ufffd", "\\", "\"", "$", "{", "}", "\t", "a"},
}

var hostStrings = []any{
	"", " ", "\n", "\r\n", "\r", "a", "A", "é", "e\u0301", "ß", "\ufffd", "\u3000 a \u2003", "a\r\nb\n\nc\r", "\u0301", "aa", "aaa", "ab", "漢字",
	"The quick (\"brown\") fox can't jump 32.3 feet, right?", "\U0001F468\u200d\U0001F469\u200d\U0001F467", strings.Repeat("\u0301", 70), "x" + strings.Repeat("\u0323\u0301", 40),
}

func (x *hostExport) text() any {
	var b strings.Builder
	one := hostPieces[x.rnd.Intn(len(hostPieces))]
	other := hostPieces[x.rnd.Intn(len(hostPieces))]
	switch x.rnd.Intn(12) {
	case 0:
		return x.pick(hostStrings)
	case 1: // a long run of marks, past where normalization cuts it
		b.WriteString(one[0])
		for range 25 + x.rnd.Intn(50) {
			b.WriteString([]string{"\u0301", "\u0323", "\u0308", "\u0344", "\u3099", "\u05b0"}[x.rnd.Intn(6)])
		}
		b.WriteString(other[0])
	case 2:
		for range 1 + x.rnd.Intn(8) {
			b.WriteRune(x.rune())
		}
	default:
		for range x.rnd.Intn(16) {
			from := one
			if x.rnd.Intn(4) == 0 {
				from = other
			}
			b.WriteString(from[x.rnd.Intn(len(from))])
		}
	}
	return b.String()
}

func (x *hostExport) shortText() any {
	set := hostPieces[x.rnd.Intn(5)]
	return strings.Repeat(set[x.rnd.Intn(len(set))], x.rnd.Intn(3))
}

// around is a text beside or inside s: the needle is a function's first
// argument and the text it is sought in the second.
func (x *hostExport) around(s string) any {
	switch x.rnd.Intn(5) {
	case 0:
		return x.text()
	case 1:
		return s
	case 2:
		runes := []rune(s)
		return string(runes[:x.rnd.Intn(len(runes)+1)])
	}
	parts := make([]string, 1+x.rnd.Intn(4))
	for i := range parts {
		parts[i] = x.shortText().(string)
	}
	return strings.Join(parts, s)
}

// number is a text that is a number, or nearly.
func (x *hostExport) number() any {
	pieces := []string{"0", "1", "12", "007", "9223372036854775808", ".", "-", "+", "e", "E5", "e-3", "_", " ", "\n", "\u00a0", "NaN", "Inf", "-Inf", "infinity", "0x1f", "0b1", "٣", "1e400", "1e-400", "d", ","}
	var b strings.Builder
	switch x.rnd.Intn(4) {
	case 0:
		return x.textOf(x.int())[1:]
	case 1:
		return rt.FormatFloat(x.float().(float64))
	case 2:
		return " " + rt.DecimalToString(x.decimal().(rt.Decimal)) + []string{"", " ", "\n"}[x.rnd.Intn(3)]
	}
	for range 1 + x.rnd.Intn(5) {
		b.WriteString(pieces[x.rnd.Intn(len(pieces))])
	}
	return b.String()
}

func (x *hostExport) rune() rune {
	for {
		limit := []int{0x250, 0x3100, 0x10000, unicode.MaxRune + 1}[x.rnd.Intn(4)]
		if r := rune(x.rnd.Intn(limit)); utf8.ValidRune(r) {
			return r
		}
	}
}

// everyCodepoint calls a function with every assigned code point but those of
// the large scripts whose characters are alike, and with a few of the rest. A text holds 32 of them, each with a
// letter, a mark or a digit beside it, so that the function's answer shows
// what each of them is.
func (x *hostExport) everyCodepoint(name string, yield func([]any) bool) {
	block := []rune{}
	flush := func() bool {
		defer func() { block = block[:0] }()
		if len(block) == 0 {
			return true
		}
		if strings.HasPrefix(name, "code_points.") {
			for _, r := range block {
				if !yield([]any{hCodepoint(int64(r))}) {
					return false
				}
			}
			return true
		}
		if name == "String.capitalize" {
			for _, r := range block {
				if !yield([]any{string(r) + "\u0307" + string(r)}) {
					return false
				}
			}
			return true
		}
		if strings.HasSuffix(name, "case_in") {
			// Each as a mark, a dotted letter and a part of a word beside a
			// sigma would be told by.
			var b strings.Builder
			for _, r := range block {
				for _, around := range []string{"a_Σ ", "aΣ_a ", "I_\u0307 ", "i_\u0307 ", "_\u0301 ", "_\u0323\u0307 "} {
					b.WriteString(strings.ReplaceAll(around, "_", string(r)))
				}
			}
			for _, locale := range []string{"en", "tr", "lt"} {
				if !yield([]any{b.String(), loc(locale)}) {
					return false
				}
			}
			return true
		}
		for _, beside := range []string{"a", "\u0301", "1", " ", ""} {
			var b strings.Builder
			for _, r := range block {
				b.WriteRune(r)
				b.WriteString(beside)
			}
			var ok bool
			switch name {
			case "strings.String.wrap":
				ok = yield([]any{b.String(), int64(1)})
			case "strings.String.normalize":
				ok = true
				for _, form := range []string{"NFC", "NFD", "NFKC", "NFKD"} {
					ok = ok && yield([]any{b.String(), hVariant("strings.NormalForm", form, nil)})
				}
			default:
				ok = yield([]any{b.String()})
			}
			if !ok {
				return false
			}
		}
		return true
	}
	for r := rune(0); r <= unicode.MaxRune; r++ {
		alike := unicode.In(r, unicode.Han, unicode.Hangul, unicode.Tangut) && r != '々'
		assigned := unicode.In(r, unicode.L, unicode.M, unicode.N, unicode.P, unicode.S, unicode.Z, unicode.Cc, unicode.Cf)
		if !utf8.ValidRune(r) || (alike || !assigned) && r%61 != 0 {
			continue
		}
		if block = append(block, r); len(block) == 32 && !flush() {
			return
		}
	}
	flush()
}

// Blobs.

var hostBlobs = []any{
	hBytes(""), hBytes("\x00"), hBytes("a"), hBytes("aa"), hBytes("aaaa"), hBytes("ab\r\ncd\r\n"), hBytes("\xff\xfe"), hBytes("héllo"), hBytes("aé€😀"),
	hBytes("a\xffb"), hBytes("a\xe2\x82"), hBytes("\xe2\x82\xe2\x82\xac"), hBytes("\xed\xa0\x80"), hBytes("\xc0\xaf"), hBytes("\xf0\x9f\x99"), hBytes("\xf4\x90\x80\x80"), hBytes("\xef\xbf\xbd"),
	hBytes("\x01\x02\x03\x04\x05\x06\x07\x08\x09"), hBytes("\xff\xff\xff\xff\xff\xff\xff\xff\xff\x01"), hBytes("\xff\xff\xff\xff\xff\xff\xff\xff\xff\x7f\x05"), hBytes("\x80\x80\x80\x80\x80\x80\x80\x80\x80\x80\x80\x80\x01"),
}

func (x *hostExport) blob() any {
	switch x.rnd.Intn(5) {
	case 0:
		return x.pick(hostBlobs)
	case 1:
		b := make([]byte, x.rnd.Intn(24))
		x.rnd.Read(b)
		return rt.Bytes(b)
	case 2: // numbers whose bytes go on
		b := make([]byte, x.rnd.Intn(24))
		for i := range b {
			b[i] = byte(0x80 | x.rnd.Intn(256))
			if x.rnd.Intn(8) == 0 {
				b[i] &= 0x7f
			}
		}
		return rt.Bytes(b)
	case 3:
		b := []byte(x.text().(string))
		if len(b) > 0 {
			b = b[x.rnd.Intn(len(b)):]
			b = b[:len(b)-x.rnd.Intn(min(len(b), 4))]
		}
		return rt.Bytes(b)
	}
	b := make([]byte, x.rnd.Intn(20))
	for i := range b {
		b[i] = "aab"[x.rnd.Intn(3)]
	}
	return rt.Bytes(b)
}

// partOf is often some of data, or as long as it.
func (x *hostExport) partOf(data rt.Bytes) any {
	switch x.rnd.Intn(4) {
	case 0:
		return x.blob()
	case 1:
		b := make([]byte, len(data))
		x.rnd.Read(b)
		return rt.Bytes(b)
	}
	start := x.rnd.Intn(len(data) + 1)
	return data[start : start+min(x.rnd.Intn(4), len(data)-start)]
}

// told is what the host function name answers for args.
func (x *hostExport) told(name string, args ...any) any {
	v, err := x.table[name](rt.NewFrame(x.ctx), args)
	if err != nil {
		x.t.Fatal(err)
	}
	return v
}

// from is up to most of pieces, one after another.
func (x *hostExport) from(pieces []string, most int) string {
	var b strings.Builder
	for range x.rnd.Intn(most + 1) {
		b.WriteString(pieces[x.rnd.Intn(len(pieces))])
	}
	return b.String()
}

// mangled is a text, half of the time with a character or two of it changed.
func (x *hostExport) mangled(text any) any {
	runes := []rune(text.(string))
	for range max(0, x.rnd.Intn(5)-2) {
		at := x.rnd.Intn(len(runes) + 1)
		others := []rune("0123456789012345678901234567899+-+-::..TtZz ,\"'{}[]\\eé٣")
		one := others[x.rnd.Intn(len(others))]
		switch {
		case at == len(runes) || x.rnd.Intn(3) == 0:
			runes = slices.Insert(runes, at, one)
		case x.rnd.Intn(2) == 0:
			runes = slices.Delete(runes, at, at+1)
		default:
			runes[at] = one
		}
	}
	return string(runes)
}

// drawn is a generator's state and the range it draws from.
func (x *hostExport) drawn() []any {
	from := x.int()
	switch x.rnd.Intn(4) {
	case 0:
		return []any{x.int(), int64(math.MinInt64), int64(math.MaxInt64)}
	case 1:
		from = int64(x.rnd.Intn(200) - 100)
		return []any{x.int(), from, from.(int64) + int64(x.rnd.Intn(100))}
	}
	return []any{x.int(), from, x.int()}
}

// The calendar.

// year is a year of the common era, one beside a rule of the calendar, or one
// far from both.
func (x *hostExport) year() any {
	switch x.rnd.Intn(4) {
	case 0:
		return x.pick([]any{int64(0), int64(-1), int64(1), int64(-4), int64(-100), int64(-400), int64(4), int64(100), int64(400), int64(999), int64(1900),
			int64(2000), int64(2024), int64(2023), int64(2100), int64(9999), int64(10000), int64(-9999), int64(-10000), int64(292277026596)})
	case 1:
		return x.int()
	}
	return int64(1600 + x.rnd.Intn(600))
}

// near is a number from least to most, and now and then one outside them.
func (x *hostExport) near(least, most int) any {
	switch x.rnd.Intn(20) {
	case 0:
		return x.int()
	case 1:
		return int64(least - 1)
	case 2:
		return int64(most + 1)
	case 3:
		return int64(most)
	}
	return int64(least + x.rnd.Intn(most-least+1))
}

func (x *hostExport) moment() []any {
	return []any{x.year(), x.near(1, 12), x.near(1, 31), x.near(0, 23), x.near(0, 59), x.near(0, 59), x.near(0, 999_999_999)}
}

func (x *hostExport) date() any {
	year := x.year()
	month := 1 + x.rnd.Intn(12)
	if x.rnd.Intn(4) == 0 {
		month = 2
	}
	days := []int64{31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31}[month-1]
	leap := x.told("calendar.date_new_raw", year, int64(2), int64(29)).(*rt.Record)
	if month == 2 && leap.Field(leap.Layout().FieldIndex("reason")) == "" {
		days = 29
	}
	day := 1 + x.rnd.Int63n(days)
	if x.rnd.Intn(4) == 0 {
		day = days
	}
	return rb.Struct("calendar.Date", "year", year, "month", int64(month), "day", day)
}

// clock is an hour, a minute, a second and a nanosecond.
func (x *hostExport) clock() []any {
	if x.rnd.Intn(6) == 0 {
		return []any{int64(23), int64(59), int64(59), int64(999_999_999)}
	}
	fraction := x.pick([]any{int64(0), int64(0), int64(5), int64(500_000_000), int64(120_000), x.rnd.Int63n(1_000_000_000)})
	return []any{x.rnd.Int63n(24), x.rnd.Int63n(60), x.rnd.Int63n(60), fraction}
}

func (x *hostExport) time() any {
	c := x.clock()
	return rb.Struct("calendar.Time", "hour", c[0], "minute", c[1], "second", c[2], "nanosecond", c[3])
}

func (x *hostExport) naive() any {
	c := x.clock()
	d := x.date().(*rt.Record)
	of := func(name string) any { return d.Field(d.Layout().FieldIndex(name)) }
	return rb.Struct("calendar.NaiveDateTime", "year", of("year"), "month", of("month"), "day", of("day"),
		"hour", c[0], "minute", c[1], "second", c[2], "nanosecond", c[3])
}

func (x *hostExport) offset() any {
	seconds := x.pick([]any{int64(0), int64(3600), int64(-18000), int64(20700), int64(64800), int64(-64800), int64(-1), x.rnd.Int63n(129601) - 64800})
	return rb.Struct("calendar.OffsetDateTime", "instant_nanos", x.instant(), "offset_seconds", seconds)
}

// instant is the nanoseconds from the epoch to a moment.
func (x *hostExport) instant() any {
	if x.rnd.Intn(3) == 0 {
		return x.int()
	}
	return x.rnd.Int63n(8_000_000_000_000_000_000) - 4_000_000_000_000_000_000
}

// zoneOffset is the nanoseconds of an offset from UTC, now and then too many
// or no whole second.
func (x *hostExport) zoneOffset() any {
	if x.rnd.Intn(8) == 0 {
		return x.pick([]any{x.int(), int64(1), int64(64_801_000_000_000), int64(-64_801_000_000_000), int64(64_800_000_000_001)})
	}
	return (x.rnd.Int63n(129601) - 64800) * 1_000_000_000
}

// span is the nanoseconds of a duration: some of each unit.
func (x *hostExport) span() any {
	if x.rnd.Intn(3) == 0 {
		return x.int()
	}
	var n int64
	for _, unit := range []int64{3_600_000_000_000, 60_000_000_000, 1_000_000_000, 1_000_000, 1_000, 1} {
		if x.rnd.Intn(2) == 0 {
			n += unit * x.rnd.Int63n(1000)
		}
	}
	return n * int64(1-2*x.rnd.Intn(2))
}

var hostLiterals = []string{"-", "/", ":", ".", " ", "'T'", "''", "'o''clock'", "年", "é", ""}

// anyPattern is a kind of pattern, and a text that may be one.
func (x *hostExport) anyPattern() []any {
	kind := x.rnd.Intn(3)
	switch x.rnd.Intn(3) {
	case 0:
		return []any{int64(kind), x.pattern(kind)}
	case 1:
		words := []string{"y", "yy", "yyyy", "M", "MMM", "MMMM", "d", "E", "EEEE", "EEEEEEE", "j", "jj", "J", "m", "s", "S", "SSS", "a", "z", "G", "H", "h", "Q", "D", "w", "Zz"}
		return []any{int64(kind), x.from(words, 5)}
	}
	letters := strings.Split("GyYuUrQqMLlwWdDFgEecabBhHKkjJCmsSAzZOvVXxnTt'' -:.é", "")
	return []any{int64(kind), x.from(letters, 6)}
}

// pattern is a fixed pattern of a kind (0 a date's, 1 a time's, 2 both).
func (x *hostExport) pattern(kind int) string {
	date := [][]string{{"yyyy", "y", "yy", "yyy", "yyyyyy", "yyyyyyyyy"}, {"MM", "M"}, {"dd", "d"}, {"D", "DD", "DDD"}}
	time := [][]string{{"HH", "H"}, {"mm", "m"}, {"ss", "s"}, {"S", "SSS", "SSSSSS", "SSSSSSSSS"}}
	fields := slices.Concat(date, time)
	switch kind {
	case 0:
		fields = date
	case 1:
		fields = time
	}
	for {
		var b strings.Builder
		whole := x.rnd.Intn(4) > 0
		if x.rnd.Intn(4) == 0 {
			fields = slices.Clone(fields)
			x.rnd.Shuffle(len(fields), func(i, j int) { fields[i], fields[j] = fields[j], fields[i] })
		}
		for _, field := range fields {
			if field[0] == "D" && x.rnd.Intn(8) > 0 || !whole && x.rnd.Intn(3) == 0 {
				continue
			}
			if x.rnd.Intn(8) > 0 {
				b.WriteString(field[0])
			} else {
				b.WriteString(field[x.rnd.Intn(len(field))])
			}
			b.WriteString(hostLiterals[x.rnd.Intn(len(hostLiterals))])
		}
		if p := b.String(); x.told("calendar.pattern_check", int64(kind), p) == "" {
			return p
		}
	}
}

// written is the arguments that write a moment by a pattern.
func (x *hostExport) written(pattern string) []any {
	d, c := x.date().(*rt.Record), x.clock()
	of := func(name string) any { return d.Field(d.Layout().FieldIndex(name)) }
	fields := rtList(of("month"), of("day"), c[0], c[1], c[2], c[3], int64(0), int64(3))
	return []any{of("year"), fields, pattern}
}

// toRead is a text a pattern of a kind may read, and the pattern.
func (x *hostExport) toRead(kind int) []any {
	pattern := x.pattern(kind)
	return []any{x.mangled(x.told("calendar.civil_format_pattern", x.written(pattern)...)), pattern}
}

// JSON.

func (x *hostExport) json(depth int) any {
	kind := x.rnd.Intn(8)
	if depth == 0 {
		kind = x.rnd.Intn(6)
	}
	of := func(variant string, payload any) any { return hVariant("json.Json", variant, payload) }
	switch kind {
	case 0:
		return of("Null", nil)
	case 1:
		return of("Bool", x.rnd.Intn(2) == 0)
	case 2:
		return of("Int", x.int())
	case 3:
		return of("Float", x.float())
	case 4, 5:
		return of("String", x.text())
	case 6:
		items := make([]any, x.rnd.Intn(4))
		for i := range items {
			items[i] = x.json(depth - 1)
		}
		return of("Arr", rtList(items...))
	}
	entries := make([]rt.MapEntry[any, any], x.rnd.Intn(4))
	for i := range entries {
		entries[i] = rt.MapEntry[any, any]{Key: x.text(), Val: x.json(depth - 1)}
	}
	return of("Obj", rt.MapOf(rt.Hash, rt.Equal, entries))
}

var hostJsonPieces = []string{
	"{", "}", "[", "]", ",", ":", " ", "\n", "\t", "\r", "\"a\"", "\"b\"", "\"a\":", "null", "true", "false", "nul", "tru", "0", "-0", "1", "-", "1.5", "01", "1e5", "1E+400",
	"1.", ".5", "1e", "-1e-7", "123456789012345678901234567890", "\"", "\\", "\"\\u00e9\"", "\"\\ud800\"", "\"\\ud83d\\ude00\"", "\"\\x\"", "\"\x01\"", "é", "\u2028", "\ufeff", "'",
}

// jsonText is JSON, or nearly.
func (x *hostExport) jsonText() any {
	pad := strings.Repeat(" ", x.rnd.Intn(2)*x.rnd.Intn(140))
	if x.rnd.Intn(3) == 0 {
		return pad + x.from(hostJsonPieces, 9)
	}
	for {
		got := x.told("json.Json.encode", x.json(3))
		if text, ok := got.(string); ok {
			return x.mangled(pad + strings.ReplaceAll(text, ",", []string{",", ", ", "\n,\t"}[x.rnd.Intn(3)]))
		}
	}
}

// URLs.

var hostURLPieces = []string{
	"a", "b", "c", "1", "/", "/", ".", "..", "&", "=", ";", "+", "%20", "%2F", "%41", "%zz", "%4", "%", "%C3%A9", "%ff", "%00", "é", " ", "漢", "?", "#", ":", "@", "~", "*", "!", "$",
	"'", "(", ",", "[", "]", "\"", "<", "|", "\\", "{", "^", "a=b", "a=b&",
}

// hostMailPieces is what the body of a message is made of: the ends of its
// lines, and what comes before them.
var hostMailPieces = []string{
	"a", "word", "a sentence of a letter, ", "=", "é", "漢", "\x00", " ", "\t", "\r", "\n", "\r\n", " \n", "\t\r\n", "\ré\n", ".", strings.Repeat("x", 74),
}

// url is a URL, or nearly.
func (x *hostExport) url() string {
	some := func(from ...string) string { return from[x.rnd.Intn(len(from))] }
	if x.rnd.Intn(5) == 0 {
		return x.from(hostURLPieces, 10)
	}
	var b strings.Builder
	b.WriteString(some("http:", "https:", "HTTP:", "ftp:", "mailto:", "a+b-c.1:", "1a:", ":", "", "", "", "é:", "urn:"))
	if x.rnd.Intn(4) > 0 {
		b.WriteString("//")
		b.WriteString(some("", "", "", "u@", "u:p@", ":@", "u:@", "a%20b:p%40@", "a b@", "u:p:q@", "@", "%zz@", "a@b@", "é@"))
		b.WriteString(some("host", "Example.com", "a.b.c", "", "127.0.0.1", "[::1]", "[fe80::1%25en0]", "[fe80::1%25e%20n]", "[fe80::1%en0]", "[::1", "::1", "a:b", "[1.2.3.4]",
			"[::ffff:1.2.3.4]", "[1:2:3:4:5:6:7:8]", "[1:2:3:4:5:6:7::]", "[1:2:3:4:5:6:7:8:9]", "[12345::]", "[::1::]", "[1:]", "[g::]", "[]", "[::1%25]", "a%20b", "a%C3%A9", "é", "a b", "a<b",
			"[::1.2.3.256]", "[::1.2.3]", "[1:2:3:4:5:6:7:1.2.3.4]", "x[::1]", "[v1.x]", "%41", "a\"b", "[::01.2.3.4]", "[::1.2..4]", "[::1.2.3.4.5]", "[:1]", "[::1%25%41]"))
		b.WriteString(some("", "", "", ":80", ":", ":x", ":8a", ":80:90", ":%38"))
	}
	for range x.rnd.Intn(4) {
		b.WriteString(some("/", "/", "/", ""))
		b.WriteString(some("a", "b", ".", "..", "", "%2F", "%2f", "a b", "é", "%C3%A9", "a:b", "*", "(x)", "[x]", "a;b", "%zz", "%ff", "%25", "a@b", "\""))
	}
	if x.rnd.Intn(3) == 0 {
		b.WriteString("?" + x.from(hostURLPieces, 4))
	}
	if x.rnd.Intn(3) == 0 {
		b.WriteString("#" + x.from(hostURLPieces, 3))
	}
	return b.String()
}

// parts is the parts of a URL, mostly of one that parses.
func (x *hostExport) parts() any {
	if x.rnd.Intn(5) > 0 {
		for {
			got := x.told("url/host.parse_parts", x.url(), false).(*rt.Record)
			if got.Variant().Name == "Ok" && !strings.Contains(x.textOf(got), "s?") {
				return rb.Restyle(got.Field(0))
			}
		}
	}
	count := 14
	if x.rnd.Intn(20) == 0 {
		count = x.rnd.Intn(17)
	}
	items := make([]any, count)
	for i := range items {
		items[i] = ""
		if x.rnd.Intn(2) == 0 {
			items[i] = x.from(hostURLPieces, 3)
		}
	}
	return rtList(items...)
}

func (x *hostExport) segments() any {
	items := make([]any, x.rnd.Intn(4))
	for i := range items {
		items[i] = x.from(hostURLPieces, 3)
	}
	return rtList(items...)
}

func (x *hostExport) texts(pieces []string, count, most int) any {
	items := make([]any, x.rnd.Intn(count))
	for i := range items {
		items[i] = x.from(pieces, most)
	}
	return rtList(items...)
}

// Case and words.

var hostLocales = []any{"en", "tr", "az", "lt", "TR", "lt-LT", "tr-TR", "az-Latn-AZ", "", "und", "-", "el"}

var hostCasePieces = strings.Split("I i J j Į į Ì Í Ĩ Ȋ İ ı K Ḯ Ĳ ß ŉ ǆ ǅ Ǆ ﬁ ᾳ ᾼ ა Ა Σ Σ σ ς a A ' . : ᶻ ʰ \u00ad \u0307 \u0307 \u0301 \u0323 \u0300 \u0344 \u0f73 \u0345 1 - 漢 é Straße", " ")

func (x *hostExport) cased() string {
	return x.from(append([]string{" ", "\n"}, hostCasePieces...), 8)
}

var hostWordPieces = []string{"user", "Id", "HTTP", "Server", "v2", "Api", "_", "-", " ", "\n", "__", "É", "é", "ǅ", "ß", "Σ", "1", "٣", ".", "'s", "I", "i", "a", "A", "\u0301", "漢"}

// Encodings.

// encoded is what the encoder answers for some blob, half of the time with a
// character or two changed, and with line ends in it.
func (x *hostExport) encoded(encoder string) string {
	args := []any{x.blob()}
	if encoder != "hex.encode" {
		args = append(args, x.rnd.Intn(2) == 0)
	}
	text := x.told(encoder, args...).(string)
	if x.rnd.Intn(4) == 0 {
		text = x.mangled(text).(string)
	}
	for range max(0, x.rnd.Intn(6)-2) {
		at := x.rnd.Intn(len(text) + 1)
		for !utf8.RuneStart((text + "a")[at]) {
			at--
		}
		text = text[:at] + []string{"\n", "\r\n", "=", "A", "\n"}[x.rnd.Intn(5)] + text[at:]
	}
	if x.rnd.Intn(4) == 0 {
		text = strings.ToUpper(text)
	}
	return text
}

// Paths and pages.

var hostPathPieces = []string{"a", "b", "c.txt", "..", "..", ".", "/", "/", "/", "//", "...", "é", " ", "\\"}

func (x *hostExport) link() string {
	schemes := []string{"http", "https", "HTTPS", "mailto", "tel", "javascript", "data", "java\nscript", " http", "htt\u212a", "a/b", "?", "#a", "", "é", "ſms"}
	return x.pick([]any{x.from(hostURLPieces, 4), schemes[x.rnd.Intn(len(schemes))] + ":" + x.from(hostURLPieces, 3)}).(string)
}

var hostHTMLPieces = []string{
	"&", "#", ";", "x", "X", "&#", "&#x", "&amp", "&amp;", "&lt", "&AMP;", "&copy", "&notin;", "&notit;", "&not", "&nLt;", "&nGt;", "&nGt", "&NotEqualTilde;", "&fjlig;", "&bogus;", "&#x;", "&#X;", "&#;",
	"38", "128", "159", "0", "55296", "1114112", "4294967361", "2147483713", "x41", "x80", "xD800", "x110000", "x100000041", "a", "é", " ", "=", "amp", "nLt", "lt", "frac12", "<b title=\"'>",
}

// hostEntityCases is each of HTML's names, alone and with a letter after it.
func hostEntityCases(t *testing.T, function string) [][]any {
	var texts []string
	for _, name := range hostEntityNames(t) {
		bare := strings.TrimSuffix(name, ";")
		switch function {
		case "html/host.named_reference":
			texts = append(texts, bare)
		case "html/host.unescape_references":
			texts = append(texts, "&"+name+"&"+bare+"&"+bare+"x;&"+bare+"=")
		}
	}
	return hostTextCases(texts...)
}

// HTTP.

var hostHeaderPieces = []string{
	"Content-Type", "content-length", "X-", "x", "-", "ETag", "accept", "a b", " ", "é", "\u212a", ":", "\n", "\r", "\t", "\"", "\\", "_", "1", "~", "Sec-Fetch-Site", "origin", "HOST", "",
}

func (x *hostExport) headerName() string { return x.from(hostHeaderPieces, 3) }

// headers is names and values one after another, sometimes with a name left
// over.
func (x *hostExport) headers(most int) any {
	var items []any
	for range x.rnd.Intn(most + 1) {
		items = append(items, x.headerName(), x.from(hostHeaderPieces, 4))
	}
	if x.rnd.Intn(8) == 0 {
		items = append(items, "A")
	}
	return rtList(items...)
}

func (x *hostExport) basicAuth() string {
	user := x.from([]string{"user", ":", "é", "", "p", "\x00", "\xff"}, 5)
	return x.pick([]any{"Basic ", "Basic ", "basic ", "BASIC ", "Bearer ", "Basic", "Ba\u017fic "}).(string) +
		x.pick([]any{base64.StdEncoding, base64.StdEncoding, base64.RawStdEncoding, base64.URLEncoding}).(*base64.Encoding).EncodeToString([]byte(user))
}

var hostCookiePieces = []string{"a", "b=1", "=", ";", "; ", ";", " ", "\t", "\"", "\"x\"", "é", ",", "\\", "\n", "SID", "c=\"d e\"", "=\"", "(", "\x7f"}

var hostDomains = []any{
	"", "", "", "example.com", ".example.com", "example.com.", ".", "..a", "a..b", "-a.com", "a-.com", "a.-b", "a-", "127.0.0.1", "1.2.3", "1.2.3.4.", "01.2.3.4", "::1", "é.com", "a_b", "1", "1a",
	strings.Repeat("a", 63) + ".b", strings.Repeat("a", 64) + ".b", "b." + strings.Repeat("a", 63), "b." + strings.Repeat("a", 64), strings.Repeat("abc.", 63) + "abc", strings.Repeat("abc.", 63) + "abcd",
}

// cookie is a cookie's parts, most of them such as a cookie has.
func (x *hostExport) cookie() any {
	flag := func() any { return x.pick([]any{"true", "false", "false", "", "TRUE", "tru"}) }
	expires := x.pick([]any{"", "", "-62135596800000000000", "-11644473600000000000", "-11644473600000000001", "+5", "x", "1_0",
		"99999999999999999999999999999999999", "-99999999999999999999999999999999999", hostNumber(x.instant())})
	items := []any{
		x.pick([]any{"a", "SID", "a", "", "a b", "é", "a\nb\rc", "__Host-x"}), x.from(append([]string{"v", "v"}, hostCookiePieces...), 4), flag(),
		x.pick([]any{"", "/", "/a b", "/é;x", "/\n", "/\""}), x.pick(hostDomains), expires, "", x.pick([]any{"", "", "0", "-1", "5", "-7", "007", "x", "99999999999999999999", "-99999999999999999999"}),
		flag(), flag(), x.pick([]any{"", "default", "lax", "strict", "none", "Lax", "x"}), flag(), "raw", "Unparsed",
	}
	if x.rnd.Intn(8) == 0 {
		items = items[:x.rnd.Intn(len(items))]
	}
	return rtList(items...)
}

func (x *hostExport) setCookie() string {
	if x.rnd.Intn(4) == 0 {
		return x.from(hostCookiePieces, 8)
	}
	var b strings.Builder
	b.WriteString(x.pick([]any{"a=b", "a=\"b c\"", " SID =31d4d96e", "a=", "a", "=b", "", "a=\"b", "a=b\"c", "a (=b", "a==", "a=\t"}).(string))
	for range x.rnd.Intn(6) {
		b.WriteString(x.pick([]any{";", "; ", "; ", ";;", " ;\t"}).(string))
		name := x.pick([]any{"Path", "domain", "MAX-AGE", "Max-Age", "Expires", "expires", "Secure", "HttpOnly", "SameSite", "samesite", "Partitioned", "Other", "é", "Path ", "", "\u212a"}).(string)
		b.WriteString(name)
		value := x.pick([]any{"/", "example.com", "1", "0", "-1", "+3", "007", "00", "9223372036854775807", "9223372036854775808", "lax", "STRICT", "None", "x", "", "a b", "\"q\"", "é"}).(string)
		if strings.EqualFold(name, "expires") {
			value = x.httpDate(hostCookieLayouts)
		}
		if x.rnd.Intn(6) > 0 {
			b.WriteString("=" + value)
		}
	}
	return b.String()
}

// The zones Go's cookie dates take, and some it does not.
var (
	hostZones         = []string{"GMT", "UTC", "GMT", "EST", "GMT+3", "GMT-11", "GMT+24", "GMT+", "+03", "+3", "-24", "-", "CEST", "WITA", "ABCD", "ABCDT", "ABCDE", "ABCDEF", "ChST", "MeST", "gmt", "AB", "", "Z"}
	hostCookieLayouts = []string{time.RFC1123, "Mon, 02-Jan-2006 15:04:05 MST", "Mon, 02-Jan-06 15:04:05 MST", time.RFC1123Z}
	hostDateLayouts   = []string{http.TimeFormat, http.TimeFormat, time.RFC850, time.ANSIC, "Mon Jan 2 15:04:05 2006", time.RFC1123, "monday, 02-JAN-06 15:04:05 MST", "Mon,  02 Jan 2006 15:04:05.999999999 GMT", time.RFC3339}
)

// httpDate is a date by one of the layouts, with another zone at times and
// often a character or two changed.
func (x *hostExport) httpDate(layouts []string) string {
	at := time.Unix(x.rnd.Int63n(1<<33)-(1<<31), int64(x.rnd.Intn(3)*1234567)).UTC()
	text := at.Format(strings.ReplaceAll(layouts[x.rnd.Intn(len(layouts))], "MST", "\x01"))
	text = strings.ReplaceAll(text, "\x01", hostZones[x.rnd.Intn(len(hostZones))])
	switch x.rnd.Intn(6) {
	case 0:
		text = x.mangled(text).(string)
	case 1:
		text = strings.Replace(text, ":", x.pick([]any{":6", ":99:", "::", " :"}).(string), 1)
	case 2:
		text = regexp.MustCompile(`\d\d`).ReplaceAllStringFunc(text, func(s string) string {
			return x.pick([]any{s, s, s, "31", "29", "00", "60", "24", "7"}).(string)
		})
	case 3:
		text += x.pick([]any{" ", "x", "\"é\\", ".5", ",25"}).(string)
	}
	return text
}

func (x *hostExport) crossOrigin() []any {
	origins := []any{"", "https://a.com", "http://a.com", "https://b.com", "https://a.com:80", "null", "a.com", "https://a.com/", "https://%zz", "https://a.com?x", "https://a.com#", "//a.com"}
	headers := []any{"Origin", x.pick(origins)}
	if x.rnd.Intn(2) == 0 {
		headers = append(headers, x.pick([]any{"Sec-Fetch-Site", "sec-fetch-site"}), x.pick([]any{"", "same-origin", "none", "cross-site", "same-site", "None"}))
	}
	if x.rnd.Intn(4) == 0 {
		headers = append(headers, "origin", x.pick(origins))
	}
	return []any{
		x.pick([]any{"POST", "POST", "PUT", "GET", "HEAD", "OPTIONS", "get", ""}), x.pick([]any{"a.com", "b.com", "", "A.com", "a.com:80"}), rtList(headers...), rtList(x.pick(origins), x.pick(origins)),
	}
}

var hostAddressPieces = []string{"a.com", "[", "]", ":", ":", "80", "::1", "é", "%en0", "[::1]", "http"}

var hostExtensionPieces = []string{
	"permessage-deflate", "permessage-deflate", "PerMessage-Deflate", "x-other", ",", ";", ";", "; server_no_context_takeover", "; client_no_context_ta\u212aeover", "; server_max_window_bits=", "; client_max_window_bits", "=", "15", "8", "\"10\"", "07", " ", "\"\"",
}

// formParts is a form's parts, now and then with one of a kind it has not.
func (x *hostExport) formParts() any {
	var items []any
	text := func() any { return rt.Bytes(x.from(hostHeaderPieces, 3)) }
	for range x.rnd.Intn(4) {
		switch x.rnd.Intn(16) {
		case 0:
			items = append(items, rt.Bytes(x.pick([]any{"", "w", " \n?\xff "}).(string)))
		case 1, 2, 3, 4, 5:
			items = append(items, rt.Bytes("v"), text(), x.blob())
		case 6, 7, 8, 9, 10:
			items = append(items, rt.Bytes("f"), text(), text(), text(), x.blob())
		default:
			n := x.rnd.Intn(4)
			items = append(items, rt.Bytes("r"), rt.Bytes(strconv.Itoa(n)))
			for range n {
				items = append(items, text(), text())
			}
			items = append(items, x.blob())
		}
	}
	return rtList(items...)
}

var hostBodyPieces = []string{
	"<!DOCTYPE HTML", "<html", "<Head", "<script", "<iframe", "<h1", "<div", "<font", "<table", "<a", "<style", "<title", "<b", "<body", "<br", "<p", "<!--", "<?xml", ">", " ", "\n", "\f", "\v",
	"%PDF-", "%!PS-Adobe-", "\xFE\xFF", "\xFF\xFE", "\xEF\xBB\xBF", "\x00\x00\x01\x00", "\x00\x00\x02\x00", "BM", "GIF87a", "GIF89a", "RIFF", "WEBPVP", "\x89PNG\r\n\x1A\n", "\xFF\xD8\xFF", "FORM", "AIFF", "ID3",
	"OggS\x00", "MThd\x00\x00\x00\x06", "AVI ", "WAVE", "\x1A\x45\xDF\xA3", strings.Repeat("\x00", 34), strings.Repeat("a", 34), "LP", "\x00\x01\x00\x00", "OTTO", "ttcf", "wOFF", "wOF2", "\x1F\x8B\x08", "PK\x03\x04",
	"Rar!\x1A\x07\x00", "Rar!\x1A\x07\x01\x00", "\x00asm", "1234", "1234", "text", "\x00", "\x1b", "\x1c", "\x00\x00\x00\x0c", "\x00\x00\x00\x10", "\x00\x00\x00\x18", "ftyp", "mp42", "isom", "mp4", "\x00\x00\x00\x08",
}

func (x *hostExport) body() any {
	body := x.from(hostBodyPieces, 6)
	switch x.rnd.Intn(8) {
	case 0:
		body = strings.Repeat(" ", 500+x.rnd.Intn(14)) + body
	case 1:
		body = []string{"\x00\x00\x00\x0c", "\x00\x00\x00\x10", "\x00\x00\x00\x14", "\x00\x00\x00\x08"}[x.rnd.Intn(4)] + "ftyp" + []string{"mp42", "isom"}[x.rnd.Intn(2)] + []string{"mp42", "0000"}[x.rnd.Intn(2)] + body + "    "
	}
	return rt.Bytes(body)
}

var hostPatternPieces = []string{"GET ", "POST\t ", "CONNECT ", "G T ", "é ", " ", "/", "/", "/", "/", "a", "example.com", "{id}", "{id}", "{ID}", "{x...}", "{$}", "{}", "{...}", "{1}", "{é٣}", "{a b}", "{", "}", "..", ".", "%2F", "é"}

func (x *hostExport) redirect() []any {
	return []any{
		x.pick([]any{"GET", "HEAD", "POST", "get"}), x.url(), x.headers(1),
		x.pick([]any{x.url(), x.from(hostPathPieces, 6), x.from([]string{"a", "/", "?", "..", "b=1", "é", "\"", "<", "'", "&", "/"}, 7)}),
		x.pick([]any{int64(301), int64(302), int64(303), int64(307), int64(308), int64(999), int64(0), int64(-1), hBig("18446744073709551616")}),
	}
}

func hostNumber(v any) string { return rt.FormatIntValue(v) }

// CSV.

var hostCSVPieces = []string{"a", "b", ",", ",", ",", "\"", "\"", "\"\"", "\n", "\n", "\r\n", "\r", " ", "\t", "é", ";", "#", "\\.", "\u00a0", "漢", "", "1"}

// csvDelimiter is a delimiter: most often a comma, and sometimes one Go
// refuses.
func (x *hostExport) csvDelimiter() any {
	return hCodepoint(int64([]rune(";\té漢a \"\n\r\x00\ufffd" + strings.Repeat(",", 20))[x.rnd.Intn(31)]))
}

func (x *hostExport) csv() []any {
	var text string
	if x.rnd.Intn(3) == 0 {
		text = x.from(append([]string{"\xff", "\xe6\xbc"}, hostCSVPieces...), 14)
	} else {
		var b strings.Builder
		width := 1 + x.rnd.Intn(3)
		for range x.rnd.Intn(5) {
			for i := range width + max(0, x.rnd.Intn(20)-18) {
				if i > 0 {
					b.WriteString(",")
				}
				b.WriteString([]string{"a", "é", "", "\"q\"", "\"a\"\"b\"", "\"x\ny\"", "\"a,\r\n\r\nb\"", " a", " \"a\"", "a b", "\"a\" ", "\"a", "a\"b"}[min(12, x.rnd.Intn(28)*2/4)])
			}
			b.WriteString([]string{"\n", "\n", "\r\n", "\n\n", "\n#c,\"\n"}[x.rnd.Intn(5)])
		}
		text = b.String()
	}
	if x.rnd.Intn(10) == 0 {
		text = "\ufeff" + text
	}
	comment := hVariant("option.Option", "None", nil)
	if x.rnd.Intn(3) == 0 {
		comment = hVariant("option.Option", "Some", hCodepoint(int64([]rune("####é,\x00\"")[x.rnd.Intn(8)])))
	}
	fields := x.pick([]any{int64(-1), int64(-1), int64(0), int64(0), int64(0), int64(1), int64(2), int64(3), x.pick(hostInts)})
	return []any{rt.Bytes(text), x.csvDelimiter(), comment, x.rnd.Intn(3) == 0, x.rnd.Intn(3) == 0, fields}
}

func hostCSVEdges() [][]any {
	none := hVariant("option.Option", "None", nil)
	var calls [][]any
	for _, text := range []string{
		"", "\n", "\r", "\r\n", "\r\r\n", "a", "a\r", "a\r\r", "a\n", "a\r\n", "a\rb\n", "\"", "\"\"", "\"\"\"", "\"a", "\"a\n", "\"a\r\n", "\"a\n\n", "\"a\n\r", "\"a\nb", "\"a\n\"b", "x\n\"a\nb\"c\"\n", "\"a\"\r", "\"a\"\r\n", "\"a\"b", "\"a\"b\"", "é\"",
		"a,b\nc", "a\nb,c", ",", ",\n,", "a,", "\"a\",", "\ufeffa", "\ufeff\ufeffa", "\ufeff", "\xff", "a,é\xff", "a\n\"é\nb\xffc\"", "  a, b", "  ", "  \n", " \n a", "\u2003a", "#a\nb",
		strings.Repeat("a", 5000) + "\"", "\"" + strings.Repeat("é,\n", 3000) + "\"x", strings.Repeat("a,b\n", 3000) + "c", strings.Repeat(" ", 4100) + "a,\"b\"\"" + strings.Repeat("c", 5000),
	} {
		for _, trim := range []bool{false, true} {
			for _, lazy := range []bool{false, true} {
				calls = append(calls, []any{rt.Bytes(text), hCodepoint(','), none, trim, lazy, int64(0)}, []any{rt.Bytes(text), hCodepoint(','), hVariant("option.Option", "Some", hCodepoint('#')), trim, lazy, int64(-1)})
			}
		}
	}
	return calls
}

// XML.

var hostXMLText = []string{"&", "<", ">", "\"", "'", "\r", "\n", "\t", "a", "é", "\x00", "\x0b", "\ufffd", "\ufffe", "\uffff", "\U0001f600", "\x7f", "]]>"}

var hostXMLNames = []string{"a", "Z", "_", "-", ".", "1", ":", "é", "\u00b7", "\u00d7", "\u0300", "\u037e", "\u203f", "\u2040", "\u3001", "\ufdd0", "\ufffd", "\U00010000", "\U000f0000", " ", "漢"}

var hostXMLPieces = []string{
	"<", ">", "/", "</", "/>", "<!", "<!--", "-->", "--", "<![CDATA[", "]]>", "]]", "<?", "?>", "<?xml ", "xml", "<!DOCTYPE ", "DOCTYPE", "a", "b", "é", "1", ":", "=", "\"", "'", " ", "\n", "\r\n", "\r", "\t", "&", ";", "&amp;", "&lt;", "&#65;", "&#x", "&#", "\x00", "\xff",
	"xmlns", "xmlns:", "version=\"1.0\"", "encoding=\"latin1\"", "×",
}

// xml is a document of elements that mostly close, with a mistake now and
// then.
func (x *hostExport) xml() any {
	if x.rnd.Intn(5) == 0 {
		return rt.Bytes(x.from(hostXMLPieces, 12))
	}
	some := func(from ...string) string { return from[x.rnd.Intn(len(from))] }
	var b strings.Builder
	b.WriteString(some("", "", "", "\ufeff"))
	if x.rnd.Intn(12) == 0 {
		b.WriteString(some("\n", " ", "x"))
	}
	b.WriteString(some("", "", "<?xml version=\"1.0\"?>", "<?xml version='1.0' encoding=\"UTF-8\" ?>", "\n"))
	if x.rnd.Intn(12) == 0 {
		b.WriteString(some("<?xml version=\"1.1\"?>", "<?xml encoding=\"latin1\"?>", "<?XML version=\"1.0\"?>", "<?xml?>", "<?xml version=1.0?>", "<?xml version= version='2'?>", "<!ELEMENT a>", "<!DOCTYPE\xff>"))
	}
	b.WriteString(some("", "", "", "\n", "", "<!-- c -->", "<!DOCTYPE a>", "<!DOCTYPE a [ <!ELEMENT a (b)> <!-- \" --> ]>\n", "<!DOCTYPE a \">\">", "<?pi x?>"))
	var element func(depth int)
	names := []string{"a", "a", "b", "p:a", "q:b", "é", "p:a:b", ":a", "a:", "xml:a", "1a", "a×"}
	name := func() string { return names[min(len(names)-1, x.rnd.Intn(6)+max(0, x.rnd.Intn(60)-53))] }
	element = func(depth int) {
		tag := name()
		b.WriteString("<" + tag)
		if depth == 0 && x.rnd.Intn(8) > 0 {
			b.WriteString(" xmlns:p=\"urn:p\" xmlns:q='urn:q'")
		}
		for range x.rnd.Intn(4) {
			b.WriteString(some(" ", " ", " ", "\n", "\r\n ", ""))
			attribute := some("x", "y", "p:x", "p:y", "q:x", "xmlns", "xmlns:p", "xmlns:r", "r:x", "xml:lang", "é", "z")
			if x.rnd.Intn(30) == 0 {
				attribute = some("xmlns:xmlns", "xmlns:xml", "a:b:c", "1", "", "xmlns:")
			}
			b.WriteString(attribute + some("=", "=", "=", " = ", "=\n"))
			value := some("v", "", "urn:p", "urn:q", "a&amp;b", "&#10;", "é", "\r\n", "a>b", "]]>", "'")
			if x.rnd.Intn(20) == 0 {
				value = some("http://www.w3.org/XML/1998/namespace", "http://www.w3.org/2000/xmlns/", "<", "&bad;", "&#0;", "\x01", "\xff", "\"", "&", "&#x110000;", "&#xD800;")
			}
			b.WriteString("\"" + value + "\"")
		}
		if x.rnd.Intn(4) == 0 {
			b.WriteString(some("/>", " />", "/ >"))
			return
		}
		b.WriteString(">")
		for range x.rnd.Intn(4) {
			switch x.rnd.Intn(5) {
			case 0, 1:
				if depth < 5 {
					element(depth + 1)
				}
			case 2:
				b.WriteString(some("text", "é\n", "a&lt;b", "&#x41;&#66;", "\r\n\r", "&quot;&apos;", "]]&gt;", "\n\n  x", " "))
			case 3:
				b.WriteString(some("<!-- c -->", "<!---->", "<![CDATA[<&]]]]>", "<![CDATA[]]>", "<![CDATA[a\r\nb]]>", "<?t d?>", "<?t?>"))
			default:
				if x.rnd.Intn(8) == 0 {
					b.WriteString(some("]]>", "<!--a--b-->", "<!--\xff-->", "<!-a>", "<![CDATX", "&x", "&bad;", "&#xg;", "&;", "\x0b", "\ufffe", "\xff", "<?xml version=\"1.0\"?>", "<!DOCTYPE a>", "</ a>", "<!--->", "< a>", "&#99999999999999999999;", "<?é×?>", "<?t\xff?>"))
				}
			}
		}
		if x.rnd.Intn(30) == 0 {
			tag = name()
		}
		if x.rnd.Intn(60) > 0 {
			b.WriteString("</" + tag + some(">", ">", ">", " >", "\n>"))
		}
	}
	element(0)
	b.WriteString(some("", "", "", "\n", "<!-- end -->", "x", "<b/>", "<?t d?>", "<!DOCTYPE a>", "</a>", "\n\n<"))
	text := b.String()
	if x.rnd.Intn(10) == 0 {
		text = text[:x.rnd.Intn(len(text)+1)]
	}
	return rt.Bytes(text)
}

func hostXMLEdges() [][]any {
	var calls [][]any
	for _, text := range []string{
		"", " ", "\ufeff", "\ufeff<a/>", "<a/>", "<a></a>", "<a>", "<a", "<", "</a>", "<a></b>", "<a>\n</a", "<a>\n<b>\n", "x", "<a/>x", "<a/><b/>", "<a/>\n<!-- c -->\n", "<a b>", "<a b=c/>", "<a b='1' b='2'/>", "<a b=\"<\"/>", "<a b='x\"y'/>", "<a\n\n=/>", "<a \n b\n>", "<a b=\n>",
		"<!>", "<!>>", "<!x>", "<!x y>", "<!DOCTYPE a [<!ENTITY b \"<>\">]>\n<a>&b;</a>", "<!DOCTYPE a [<b><!--c--><!-d>]><a/>", "<!DOCTYPE a", "<!DOCTYPE a \"", "<!DOCTYPE <!->><a/>", "<!DOCTYPE <!-->--> ><a/>", "<a/><!DOCTYPE a>", "<!-", "<!--", "<!-- -", "<!--->-->", "<!--a---->", "<![", "<![CDATA[a]]>", "<a><![CDATA[a", "<a><![CDATA[]]]></a>",
		"<?", "<??>", "<?a", "<?a ?", "<? a?>", "<?xml", "<?xml version=\"1.0\"?><a/>", " <?xml version=\"1.0\"?><a/>", "<?xml version=\"\"?><a/>", "<?xml version=\"1.0?><a/>", "<?xml encoding='Utf-8'?><a/>", "<?xml encoding='\"é\xff'?><a/>", "<?xml version='2.0' encoding='x'?>",
		"<a>&", "<a>&#", "<a>&#x", "<a>&a", "<a>&#1", "<a>&#65</a>", "<a>&#x41</a>", "<a>&lt</a>", "<a>&é;</a>", "<a>&\xff;</a>", "<a>]]&gt;]]</a>", "<a>]]]></a>", "<a>]&#93;></a>", "<a>\r\n\r\r\n</a>", "<a>\r&#10;\n</a>", "<a>\x00</a>", "<a>\xff\x00</a>", "<a>\x00\xff</a>", "<a>é\xe9</a>",
		"<a xmlns=''/>", "<a xmlns='u'><b xmlns=''/></a>", "<a xmlns:p=''/>", "<p:a/>", "<a p:b='1'/>", "<p:a xmlns:p='u'></p:a>", "<a xmlns:p='u' xmlns:q='u' p:x='1' q:x='2'/>", "<a xmlns='u' x='1' xmlns:p='u' p:x='2'/>", "<xmlns:a/>", "<xmlns/>", "<a xml:b='1'/>", "<xml:a/>",
		"<a xmlns='u' xmlns='v'/>", "<a xmlns:p='u' xmlns:p='v'/>", "<a xmlns:xml='http://www.w3.org/XML/1998/namespace'/>", "<a xmlns:p='http://www.w3.org/2000/xmlns/'/>", "<a xmlns='http://www.w3.org/2000/xmlns/'/>", "<\xffa/>", "<a\xff/>", "<aé·/>", "<·/>", "<a::b/>", "<a >\n</a\n>", "<a></a b>",
		"<a>" + strings.Repeat("é", 5000) + "\x01</a>", strings.Repeat("<a>\n", 1000), strings.Repeat("<a>", 1000) + strings.Repeat("</a>", 1000) + "</b>", "<a " + strings.Repeat(" ", 5000) + "é='1'  =",
	} {
		calls = append(calls, []any{rt.Bytes(text), false}, []any{rt.Bytes(text), true})
	}
	return calls
}

// TOML.

var hostTOMLText = []string{"a", "é", "\"", "\\", "\b", "\t", "\n", "\f", "\r", "\x00", "\x1f", "\x7f", "\u0080", "\U0001f600", "'", "#"}

var hostTOMLPieces = []string{
	"a", "b", "c", "\"a\"", "'b'", "\"\"", "=", " = ", " = ", ".", ",", ", ", "[", "]", "[[", "]]", "{", "}", "\n", "\n", "\r\n", "\r", " ", "\t", "#", "# x\n", "\"", "'", "\"\"\"", "'''", "\\", "\\u00e9", "\\x4", "\\ ",
	"1", "0", "-", "+", "_", ".5", "e", "inf", "nan", "true", "false", "0x", "0b1", "2026-01-02", "T", "Z", "07:32", ":", "é", "ª", "٣", "\x00", "\x7f", "${",
}

// tomlScalars are values, and the ones past the blank text are wrong.
var hostTOMLScalars = []string{
	"1", "-17", "+0", "0", "1_000", "0xDEAD_beef", "0o755", "0b1101", "9223372036854775807", "-9223372036854775808", "1.0", "-0.0", "3.14_15", "1e6", "1E+06", "6.626e-34", "1e6_0", "inf", "+inf", "-inf", "nan", "-nan", "+nan", "1e22", "123456789.0", "1e-400", "true", "false",
	"2026-01-02", "2026-01-02 ", "07:32", "07:32:01.500", "23:59:59.1234567891", "2026-01-02T07:32:01", "2026-01-02 07:32", "2026-01-02t07:32:01.25z", "2026-01-02T07:32Z", "2026-01-02T07:32:01+05:30", "2026-01-02T07:32:01-00:00", "2026-01-02T07:32:01.010-18:00", "0000-01-01", "2024-02-29",
	"\"\"", "''", "\"é\\u00e9\\U0001F600\\x41\\t\\\\\\\"\\e\"", "'C:\\a\"b'", "\"\"\"\"\"\"", "\"\"\"\na\"b\"\"c\"\"\"\"\"", "\"\"\"a \\\n   \r\n b\\\\ \\\"\"\"\"", "''''''", "'''\r\na''b\n'c'''''", "\"\"\"\\  \n\\\n\"\"\"",
	"",
	"01", "+01", "00", "0-1", "0:1", "1__0", "_1", "1_", "0x", "0xg", "0x_1", "0xA_", "+0x1", "-0b1", "0b2", "0b12", "0o8", "0X1", "9223372036854775808", "-9223372036854775809", "0xFFFFFFFFFFFFFFFF", "1.", ".5", "1.e5", "1._5", "1_.5", "01.5", "1.5.6", "1e", "1e5-3", "1e999", "-1e999", "1e+", "+", "-", "+a", "--1", "+.5", "+inn", "-nam", "-i", "infa", "inan", "iatrue", "in", "nil", "i", "n", "True", "trues", "é", "ª", "×", "٣", "null", "a",
	"2026-13-01", "2026-02-29", "2026-1-2", "7:32", "07:3", "24:00", "07:60:00", "07:32:60", "2026-01-02T7:32:01", "2026-01-02T07:32:01+24:00", "2026-01-02T07:32:01+25:00", "2026-01-02T07:32:01+18:01", "2026-01-02T07:32:01-18:01", "2026-01-02T07:32:01+05:60", "2026-01-02T07:32:01+0530", "2026-01-02T", "2026-01-02 a", "10000-01-01", "2026-01-02T07:32:01.", "1-", "1:",
	"\"", "'", "\"a\n\"", "'a\n'", "\"a\r\n\"", "\"\"\"a", "'''a", "'''a''", "\"\"\"\"\"\"\"\"\"", "''''''''''", "\"\\q\"", "\"\\", "\"\\u12\"", "\"\\uD800\"", "\"\\U00110000\"", "\"\\UFFFFFFFF\"", "\"\\xg0\"", "\"\\ \"", "\"\"\"\\ a\"\"\"", "\"\"\"\\é\"\"\"", "\"\"\"\\", "\"a\x01\"", "'\x7f'", "\"\"\"\r\"\"\"", "\"a\"b", "\"a\"\"b\"", "a.b", "=",
}

// tomlValue is a value, with a mistake now and then.
func (x *hostExport) tomlValue(depth int) string {
	some := func(from ...string) string { return from[x.rnd.Intn(len(from))] }
	kind := x.rnd.Intn(10)
	if depth > 3 {
		kind = 9
	}
	var b strings.Builder
	switch kind {
	case 0, 1:
		b.WriteString("[")
		for i := range x.rnd.Intn(4) {
			if i > 0 {
				b.WriteString(some(",", ", ", " , ", ",\n", ", # c\n"))
			}
			b.WriteString(some("", "", " ", "\n", "# c\r\n\t"))
			b.WriteString(x.tomlValue(depth + 1))
		}
		b.WriteString(some("", "", " ", ",", "\n", ",\n", "# c\n"))
		if x.rnd.Intn(40) == 0 {
			b.WriteString(some(",,", "a", "}", "é", "\x00", "=", ";"))
		}
		b.WriteString(some("]", "]", "]", "]", "]", "]", "]", "]", "]", "]", "]", "]", ""))
	case 2, 3:
		b.WriteString("{")
		for i := range x.rnd.Intn(4) {
			if i > 0 {
				b.WriteString(some(",", ", ", ",\n", "\n,", ", # c\n"))
			}
			b.WriteString(some("", "", " ", "\n", "# c\n"))
			b.WriteString(x.tomlKey() + some("=", " = ", " ="))
			b.WriteString(x.tomlValue(depth + 1))
		}
		b.WriteString(some("", "", " ", ", ", "\n", ",\n"))
		if x.rnd.Intn(40) == 0 {
			b.WriteString(some(",,", "a", "]", "é", ".a=1", "=1", ";"))
		}
		b.WriteString(some("}", "}", "}", "}", "}", "}", "}", "}", "}", "}", "}", "}", ""))
	default:
		right := slices.Index(hostTOMLScalars, "")
		if x.rnd.Intn(12) == 0 {
			return hostTOMLScalars[x.rnd.Intn(len(hostTOMLScalars))]
		}
		return hostTOMLScalars[x.rnd.Intn(right)]
	}
	return b.String()
}

func (x *hostExport) tomlKey() string {
	parts := make([]string, 1+max(0, x.rnd.Intn(5)-2))
	for i := range parts {
		parts[i] = []string{"a", "b", "c", "d", "e", "f", "a", "b", "c", "-1", "2_", "\"a\"", "'b'", "\"\"", "'a.b'", "\"\\u00e9\\n\\\"\\u0001\"", "\"é\"", "'\\'"}[x.rnd.Intn(18)]
	}
	if x.rnd.Intn(60) == 0 {
		parts[0] = []string{"", "é", "\"a", "\"a\"b", "a b", "\"\\q\"", "$", "\"\"\"a\"\"\"", "'\n'", "a\n"}[x.rnd.Intn(10)]
	}
	return strings.Join(parts, []string{".", ".", ".", " . ", "\t."}[x.rnd.Intn(5)])
}

func (x *hostExport) toml() string {
	if x.rnd.Intn(6) == 0 {
		return x.from(hostTOMLPieces, 12)
	}
	some := func(from ...string) string { return from[x.rnd.Intn(len(from))] }
	var b strings.Builder
	if x.rnd.Intn(12) == 0 {
		b.WriteString("\ufeff")
	}
	for range x.rnd.Intn(8) {
		b.WriteString(some("", "", "", "\n", "  ", "# é\n", "#\t\r\n"))
		switch x.rnd.Intn(5) {
		case 0:
			b.WriteString(some("[", "[", "[ ") + x.tomlKey() + some("]", "]", " ]"))
		case 1:
			b.WriteString("[[" + x.tomlKey() + some("]]", "]]", " ]]"))
		default:
			b.WriteString(x.tomlKey() + some("=", " = ", " =\t") + x.tomlValue(0))
		}
		if x.rnd.Intn(50) == 0 {
			b.WriteString(some("x", "]", "\r", "\x00", "#\x01", "= 1", ",", "é", "\"", "# \r"))
		}
		b.WriteString(some("\n", "\n", "\n", "\r\n", " # c\n", " \n\n"))
	}
	text := b.String()
	if x.rnd.Intn(15) == 0 {
		runes := []rune(text)
		text = string(runes[:x.rnd.Intn(len(runes)+1)])
	}
	return text
}

// tomlLiteral is a document cut into a literal's statics, mostly where a key or
// a value was, and something for each slot.
func (x *hostExport) tomlLiteral() (statics, slots any) {
	text := x.toml()
	var cuts, values []any
	for len(cuts) < 4 && x.rnd.Intn(4) > 0 {
		at := strings.IndexAny(text, "=[,\n{")
		if x.rnd.Intn(4) == 0 {
			at = x.rnd.Intn(len(text)+1) - 1
			for at >= 0 && at+1 < len(text) && !utf8.RuneStart(text[at+1]) {
				at--
			}
		}
		before, after := text[:at+1], text[at+1:]
		if x.rnd.Intn(4) > 0 {
			after = strings.TrimLeft(after, "0123456789abcdef \"'-_")
		}
		if x.rnd.Intn(3) == 0 {
			after = " " + after
		}
		cuts, text = append(cuts, before), after
	}
	cuts = append(cuts, text)
	for range max(0, len(cuts)-1-max(0, x.rnd.Intn(8)-6)) {
		values = append(values, []string{"1", "\"a\"", "a", "\"", "\"a\\\"b\"", "\"a\"b\"", "\"a\nb\"", "\"a\\", "é", "\"é\"", ""}[x.rnd.Intn(11)])
	}
	return rtList(cuts...), rtList(values...)
}

func hostTOMLEdges(name string) [][]any {
	texts := []string{
		"", "\ufeff", "\ufeff\ufeff", "\ufeffa = = 1", "\ufeffa = 1\na = 2", "\x00", "a\x00", "\ufeffabcde\x00", "abcdef\x00", "a = 1", "a", "a =", "a = ", "a = \n", "=", "= 1", ".a = 1", "a. = 1", "a..b = 1", "a = 1 b = 2", "a = 1 # c", "a = 1 #", "#", "# é", "#\x01", "\r", "\r\n", "a\r=1", "é = 1", "a\n= 1", "a.\nb = 1", "\"a\" . 'b' = 1",
		"[", "[]", "[ ]", "[a", "[a]", "[a]b", "[a] # c", "[a.]", "[.a]", "[a..b]", "[a b]", "[\"a\".'b']", "[\"a]", "[a\n]", "[[", "[[]]", "[[a", "[[a]", "[[a] ]", "[[a]]", "[[a]]]", "[ [a]]", "[é]",
		"[a]\n[a]", "[a.b]\n[a]\n[a.b]", "[a.b]\n[a]\nb = 1", "a.b = 1\n[a]", "a.b = 1\n[a.b]", "a.b = 1\n[a.c]", "a = 1\n[a]", "a = 1\n[a.b]", "a = 1\na.b = 2", "a.b = 1\na = 2", "a.b = 1\na.c = 2", "[a]\n[[a]]", "[[a]]\n[a]", "[[a]]\n[a.b]\n[[a]]\n[a.b]", "[[a.b]]\n[a]\nc = 1", "a = []\n[[a]]", "a = [{b = 1}]\n[[a]]", "a = [{b = 1}]\n[a.c]", "[[a]]\n[[a.b]]\n[[a.b]]\nc = 1",
		"a = {}\n[a]", "a = {}\na.b = 1", "a = {b = 1}\n[a.c]", "a = {b = 1, b = 2}", "a = {b.c = 1, b.d = 2}", "a = {b.c = 1, b = 2}", "a = {b = 1, b.c = 2}", "a = {b = {c = 1}, b.d = 2}", "a = [1]\na = {b = 1}", "a = [1]\na = [2]", "a = {b = [1], b = [2]}", "a = [{b = [1]}, {b = [2]}]", "a = [{b.c = 1}, {b.c = 2}]", "a = [{b = {c = 1}}, {b = {c = 2}}]", "a = [[{b = 1}], [{b = 1}]]", "a = [{b = 1, b = 2}]", "a = {b = [{c = 1}, {c = 2, d.e = 3}]}\n",
		"\"\" = 1", "\"\" = [1]\n\"\" = [2]", "\"\" = {a = 1}", "\"\" = {a = 1}\n\"\".b = 1", "[\"\"]\na = [1]\n\"\" = [1]", "[a]\n\"\" = [1]\n[a]", "[a]\n\"\" = [1]\n\"\" = 2", "'a.b' = 1\na.b = 2", "b = 1\na = 2\nc.z = 1\nc.y = 2", "a = {\n}", "a = {b = 1,}", "a = {,}", "a = {b = 1,,}", "a = {b = 1,\n}", "a = {b}", "a = {b = 1 c = 2}", "a = {b = 1", "a = {", "a = [", "a = [1", "a = [1,", "a = [,]", "a = [1,,2]", "a = [1 2]", "a = [1]]", "a = [}", "a = {]", "a = [# c", "a = [1 # c\n]", "a = {# c\n}",
		"o = 2026-01-01T00:00:00+20:00\np = 2026-01-01T00:00:00-20:00", "a.\"é b\" = [2026-01-01T00:00:00+20:00]", "[[a]]\nb = 2026-01-01T00:00:00-23:59",
		"a = " + strings.Repeat("[", 2000) + strings.Repeat("]", 2000), "a = " + strings.Repeat("[", 2000), "a = " + strings.Repeat("{a = ", 200) + "1" + strings.Repeat("}", 200), "a = " + strings.Repeat("[{a = ", 200) + "1" + strings.Repeat("}]", 200), strings.Repeat("a.", 200) + "a = 1\n" + strings.Repeat("a.", 100) + "b = 2", "a = \"" + strings.Repeat("é", 5000) + "\n",
	}
	for _, value := range hostTOMLScalars {
		texts = append(texts, "a = "+value, "\"é\" = "+value+"\n", "a = ["+value+"]", "a = {b = "+value+" }")
	}
	var calls [][]any
	for _, text := range texts {
		if name == "toml/host.decode" {
			calls = append(calls, []any{text})
			continue
		}
		calls = append(calls, []any{rtList(text)}, []any{rtList(text, "")}, []any{rtList("\"é\" = ", "\n"+text)}, []any{rtList(text+"\nz = ", "\n")})
	}
	if name == "toml/host.decode" {
		return calls
	}
	for _, parts := range [][]any{
		{}, {"", ""}, {"", " = 1"}, {"a = \"", "\""}, {"a = '", "'"}, {"a = \"\"\"\n", "\"\"\""}, {"a = '''", "'''"}, {"# ", ""}, {"a", " = 1"}, {"a = 1", ""}, {"a = ", "1"}, {"a = ", "\r\nb = 1"}, {"[", "]"}, {"[a.", "]"}, {"[[", "]]"}, {"[a]", ""}, {"a.", ".b = ", ""}, {"a = [", ", ", "]"}, {"a = {", " = ", "}"}, {"a = ", " = "}, {"a = = ", " x"}, {"a = [1 ", "]"},
		{"", "", ""}, {"a = ", "\na = ", ""}, {"a = ", "\n", " = 1\n", " = 1"}, {"a = 1 ", ""}, {"a = = 1\nb = 2", ""}, {"a = 1\na = 2\nb = 2  ", ""}, {"é = \"é\" ", " = 1"}, {"a = \"\\\"", "\""}, {"a = \"\"\"\"\"", "\"\"\"\"\"", ""}, {"'a", "' = 1"}, {"a = [ # c\n", "\n# d\n]\n", " = 1"}, {"a = {} ", ""}, {"a = {b = 1, ", " = 1}"}, {"a = ", "}"}, {"a = 2026", "-01-02"},
	} {
		calls = append(calls, []any{rtList(parts...)})
	}
	if name == "toml/host.build" {
		for i := range calls {
			calls[i] = append(calls[i], rtList("\"a\"", "b", "1"))
		}
	}
	return calls
}

// Digests.

// algorithm is the number of a hash algorithm.
func (x *hostExport) algorithm() any { return int64(x.rnd.Intn(13)) }

// longBlob is octets, as often as not of a length beside a block's end.
func (x *hostExport) longBlob() any {
	if x.rnd.Intn(3) == 0 {
		return x.blob()
	}
	lengths := []int{0, 1, 3, 4, 20, 31, 32, 55, 56, 63, 64, 65, 111, 112, 119, 127, 128, 129, 200, 256}
	n := lengths[x.rnd.Intn(len(lengths))]
	if x.rnd.Intn(40) == 0 {
		n = 5000 + x.rnd.Intn(7000)
	}
	b := make([]byte, n)
	x.rnd.Read(b)
	return rt.Bytes(b)
}

// hostShakeLengths are lengths beside a block's end, and two past memory.
var hostShakeLengths = []any{int64(0), int64(1), int64(32), int64(135), int64(136), int64(137), int64(168), int64(169), int64(500), int64(math.MaxInt64), hBig("18446744073709551616")}

var hostKeyLengths = []any{int64(1), int64(16), int64(20), int64(32), int64(33), int64(64), int64(65), int64(100), int64(255*16 + 1), int64(255 * 20), int64(255*64 + 1), int64(1 << 40), hBig("18446744073709551616")}

// hostCases is the calls of a function whose arguments chance seldom makes.
var hostCases = map[string][][]any{
	"duration.render_nanos": hostEach(hostInts),
	"json.Json.decode": append(hostTextCases(
		"", " ", "null", "nulL", "nul", "1 2", "1 ]", "1 }", "1 ,", "[1,]", "{\"a\":1,}", "{\"a\":1,\"a\":2}", "{\"a\" 1}", "{1:2}", "[1 2]", "[", "[1", "[1,", "{", "{\"a\"", "{\"a\":", "{\"a\":1", "\"a", "\"a\\",
		"-", "-0", "-0.0", "0.1", "00", "1.", "1e400", "-1e400", "1e-400", "9223372036854775808", "1.0", "1e2", "\"\\ud800\"", "\"\\udc00\\ud800\"", "\"\\ud83d\\ude00\"", "\"\\u12\"", "\"\\q\"", "\"\t\"", "\"\x7f\"",
		"\ufeff1", "é", "[é]", "[1,\n  x]", "[\r\n1,\r\n?]", "// a", "NaN", "True", "'a'", "\v1",
	), append(hostJsonDepths(), hostJsonEdges()...)...),
	"calendar.date_parse_raw": hostTextCases(
		"2024-02-29", "2023-02-29", "1900-02-29", "2000-02-29", "2100-02-29", "0000-01-01", "0000-02-29", "-0001-12-31", "-0004-02-29", "+12024-01-01", "12024-01-01", "-0000-01-01", "+2024-01-01", "24-01-01", "2024-1-1",
		"2024-13-01", "2024-00-01", "2024-01-00", "2024-01-32", "2024-04-31", "2024-01-01T", " 2024-01-01", "2024/01/01", "20240101", "", "-", "+", "99999999999999999999-12-31", "2024-+1-01", "2024-01--1", "٢٠٢٤-01-01", "2024-01-01é",
	),
	"calendar.time_parse_raw": hostTextCases(
		"00:00:00", "23:59:59", "23:59:60", "24:00:00", "12:30", "12:30:", "12:60:00", "12:30:45.", "12:30:45.1", "12:30:45.123456789", "12:30:45.1234567891", "12:30:45.+1", "12:30:45.-5", "12:30:45,5", "1:02:03", "+1:02:03", "-1:00:00",
		"12:30:45Z", "12", "", ":", "::", "12:30:45.000000000", "12:30:45.0000000000", " 12:30:45",
	),
	"calendar.naive_parse_raw": hostTextCases(
		"2024-02-29T12:30:45", "2024-02-29 12:30:45", "2024-02-29t12:30:45", "2024-02-29T", "2024-02-29", "T12:30:45", "2024-02-30T12:30:45", "2024-02-29T24:00:00", "2016-12-31T23:59:60", "-0001-12-31T23:59:59.999999999",
		"2024-02-29T12:30:45Z", "2024-02-29T12:30:45+01:00", "2024-02-29T12:30", "2024-02-29  12:30:45", "",
	),
	"calendar.offset_parse_raw": hostTextCases(
		"2024-02-29T12:30:45Z", "2024-02-29T12:30:45z", "2024-02-29T12:30:45+00:00", "2024-02-29T12:30:45-00:00", "2024-02-29T12:30:45+18:00", "2024-02-29T12:30:45+18:01", "2024-02-29T12:30:45-18:00", "2024-02-29T12:30:45+5:45",
		"2024-02-29T12:30:45+0545", "2024-02-29T12:30:45+05", "2024-02-29T12:30:45+05:60", "2024-02-29T12:30:45+05:45:30", "2024-02-29T12:30:45++1:+1", "2024-02-29T12:30:45", "2024-02-29T12:30:45+", "2024-02-29Z", "Z", "",
		"-0001-01-01T00:00:00+18:00", "9999-12-31T23:59:59.999999999-18:00", "2016-12-31T23:59:60Z", "2024-02-29T12:30:45+01:00[Europe/Paris]",
	),
	"url/host.parse_parts": append(hostEach(hostURLs, false), hostEach(hostURLs, true)...),
	"url/host.query_error": hostTextCases("", "a", "a=b", "a=b&c", "a;b", "a=%zz", "a=%zz&b;c", "&&", "=", "a=b=c", "%", "+=+"),
	"url/host.query_pairs": hostTextCases("", "a", "a=b", "a=b&c", "a;b", "a=%zz", "a=%zz&b;c", "&&", "=", "a=b=c", "%", "+=+", "a=%ff"),
	"String.capitalize":    hostTextCases("", "istanbul", "ǆemal", "ßa", "ﬁn", "ΣΑΣ", "ΣΑΣ.", "e\u0301A", "\r\nA", "\u0301A"),
	"hash.pbkdf2_sha256": {
		{hBytes("password"), hBytes("salt"), int64(1), int64(0)}, {hBytes("password"), hBytes("salt"), int64(1), hBig("18446744073709551616")},
		{hBytes("password"), hBytes("salt"), int64(1), int64(math.MaxInt64)}, {hBytes("password"), hBytes("salt"), int64(4096), int64(32)},
	},
	"testing.last_or":   {{rtList(), int64(1)}, {rtList("a", int64(2)), int64(1)}},
	"path/host.clean":   hostTextCases("", ".", "..", "/", "//", "/..", "/../..", "../..", "a/..", "a/../..", "/a/../..", "a/b/", "a//b", "./a", "a/.", "a/./b/..", "...", "..a", "a..", ".a/..", "../a", "/.", "a/b/../../../c"),
	"path/host.base":    hostTextCases("", ".", "..", "/", "//", "a/..", "/..", "a/", "a//", "/a", "a/b/.", "a/b/..", "../.."),
	"path/host.dir":     hostTextCases("", ".", "..", "/", "//", "a", "/a", "a/", "a//", "a/b", "/a/b/", "../..", "a/../b", "//a//b"),
	"path/host.join":    {{rtList()}, {rtList("")}, {rtList("", "")}, {rtList("", "a")}, {rtList("a", "")}, {rtList("/", "a")}, {rtList("a", "/b")}, {rtList("a", "..", "b")}, {rtList("", "/")}, {rtList("a", "..")}, {rtList("..", "a")}},
	"base64.decode":     hostTextCases(hostBase64...),
	"base64.decode_url": hostTextCases(hostBase64...),
	"hex.decode":        hostTextCases("", "0", "00", "0g", "g0", "0é", "é", "ABcd", "abc", "abg", "a\n", "00 11", "00\x7f", "000", "g", "\"0", "'0", "\\0"),
	"html/host.filter_url": hostTextCases(
		"", ":", "a", "http:", "HTTP://a", "javascript:alert(1)", "a/b:c", "?a:b", "#a:b", "tel:1", "mailto:a", "data:x", "java\tscript:x", " http:a", "http :a", "//a:80", "a:b", "\x00http:a",
	),
	"http/host.canonical_key":      hostTextCases("", "content-type", "ETAG", "x-é", "a b", "www-authenticate", "-a", "a--b", "x_y-z", "te", "TE", "dnt"),
	"http/host.status_text":        hostStatuses(),
	"http/host.cipher_suites":      {{false}, {true}},
	"http/host.cipher_suite_name":  append(hostEach(hostInts), hostSuites()...),
	"http/host.parse_http_version": hostTextCases("", "HTTP/1.1", "HTTP/1.0", "HTTP/2.0", "HTTP/2", "http/1.1", "HTTP/1.1 ", "HTTP/+.1", "HTTP/a.1", "HTTP/1.10", "HTTP/1,1", "HTTP/é1"),
	"http/host.basic_auth":         hostTextCases("", "Basic", "Basic ", "Basic QQ==", "Basic Og==", "Basic YTpi", "Basic YTpiOmM=", "Basic YTpiOmM", "Basic YTpi\n", "Basic /zo6", "basic YTpi", "Basic  YTpi", "Basié"),
	"http/host.split_host_port":    hostTextCases("", ":", "a", "a:", ":80", "a:80", "[::1]:80", "[::1]", "::1", "[", "[]", "[]:", "[a]b:80", "[a]:b:80", "[[a]:80", "a]:80", "[a]]:80", "a[:80", "[a:80", "a:b]", "[a]:[80", "[a]:80]"),
	"http/host.ws_accept_key":      hostTextCases("", "dGhlIHNhbXBsZSBub25jZQ=="),
	"http/host.ws_valid_key?":      hostTextCases("", "dGhlIHNhbXBsZSBub25jZQ==", "dGhlIHNhbXBsZSBub25jZQ", "dGhlIHNhbXBsZSBub25jZQ=", "dGhlIHNhbXBsZSBub25jZQ==\n", "AAAA"),
	"http/host.ws_deflate_response": {
		{rtList()}, {rtList("permessage-deflate")}, {rtList("permessage-deflate; client_max_window_bits")}, {rtList("permessage-deflate; server_max_window_bits=10", "permessage-deflate")}, {rtList("a, permessage-deflate")},
		{rtList("permessage-deflate;")}, {rtList("permessage-deflate, ;")}, {rtList("permessage-deflate; server_max_window_bits=015")}, {rtList("permessage-deflate; client_max_window_bits=7")},
		{rtList("permessage-deflate; client_max_window_bits; client_max_window_bits")}, {rtList("permessage-deflate; x")}, {rtList("permessage-deflate; server_no_context_takeover=1")},
	},
	"http/host.check_pattern": hostTextCases(
		"", "/", " /", "GET /", "GET  /a", "GET", "GET ", "a", "/{", "/{}", "/{a}b", "/a{b}", "/{a}/{a}", "/{a...}/", "/{$}/", "/{$}", "/{a...}", "{a}/", "a{b}/", "GET a{b}/", "GET /a/../b", "/a/../b", "GET //", "//", "CONNECT /..", "G(T /", "\t/",
		"GET a.com", "/{a-b}", "/{_}", "/{1a}", "/{a1}", "/{...}", "/a/", "GET /a/", "GET /a/./", "/{\"}", "GET /é/{é}/{é}",
	),
	"http/host.format_time": append(hostEach(hostInts), []any{hBig("4611686018427387904000000001")}, []any{hBig("-4611686018427387904000000001")}, []any{hBig("4611686018427387904000000000")}, []any{hBig("-4611686018427387904000000000")},
		[]any{hBig("-62135596800000000000")}, []any{hBig("-62135596800000000001")}, []any{hBig("-62167219200000000001")}, []any{hBig("253402300800000000000")}),
	"http/host.parse_time": hostTextCases(
		"", "Sun, 06 Nov 1994 08:49:37 GMT", "Sunday, 06-Nov-94 08:49:37 GMT", "Sun Nov  6 08:49:37 1994", "Sun, 06 Nov 1994 08:49:37 UTC", "Sun, 6 Nov 1994 08:49:37 GMT", "sun, 06 nov 1994 08:49:37 GMT", "Mon, 30 Feb 2023 00:00:00 GMT",
		"Sun Feb 29 00:00:00 2023", "Sun Nov 6 08:49:60 1994", "Sun Nov 6 08:49:37.5 1994", "Sun Nov 6 08:49:37.1234567891 1994", "Sun Nov 6 8:49:37 1994", "Sun Nov 6 08:9:37 1994", "Sun Nov 6 08:49:37 1994 x", "Sun Nov 6 08:49:37 199", "Sun Nov 6 08:49:37 1a94",
		"Sunday, 06-Nov-69 08:49:37 GMT", "Sunday, 06-Nov-68 08:49:37 GMT", "Sunday, 06-Nov-94 08:49:37 GMT+3", "Sunday, 06-Nov-94 24:49:37 GMT", "é", "\"\\\x7f", "Sun", "Sun ", "Sun N", "Mon Jan 1 00:00:00 0001", "Mon Jan 32 00:00:00 2001", "Mon Jan 0 00:00:00 2001",
	),
	"http/host.parse_cookie": hostTextCases(
		"", " ", ";", "a=b", "a=b; c=d", "a=b;", "a", "a=\"b\"", "a=\"", "a=\"\"", "a =b", "a= b", " a=b ", "a=b;;c=d", "é=1", "a=é", "a=b,c", strings.Repeat("a=b;", 2999)+"a=b", strings.Repeat("a=b;", 3000)+"a=b",
	),
	"http/host.parse_set_cookie": hostTextCases(
		"", " ", ";", ";a=b", "a=b;", "a=b; Path=/; Domain=x; Max-Age=1; Secure; HttpOnly; SameSite=Lax; Partitioned", "a=b; Expires=Mon, 01 Jan 0001 00:00:00 GMT", "a=b; expires=Sun, 06 Nov 1994 08:49:37 GMT; expires=x", "a=b; expires=x; expires=Sun, 06-Nov-1994 08:49:37 GMT",
		"a=b; Path=\"/\"", "a=b; max-age=", "a=b; samesite", "a=b; é=1", "a=b; x=é", "a=b; Expires=Sun, 06 Nov 1994 08:49:37 EST", "a=b; Expires=Fri, 31 Dec 1600 23:59:59 GMT",
	),
	"http/host.encode_multipart": {{rtList()}, {rtList(rt.Bytes("r"), rt.Bytes("x"), rt.Bytes("d"))}},
	"csv/host.encode": {
		{rtList(), hCodepoint(','), false}, {rtList(""), hCodepoint(','), false}, {rtList(""), hCodepoint(','), true}, {rtList(""), hCodepoint('"'), true}, {rtList("", ""), hCodepoint(','), true}, {rtList("\\."), hCodepoint(','), false},
		{rtList("a\r\nb\rc\nd"), hCodepoint(','), true}, {rtList("a\r\nb\rc\nd"), hCodepoint(','), false}, {rtList("a", "b"), hCodepoint('é'), false}, {rtList("aé", "\u3000"), hCodepoint('é'), false}, {rtList("a"), hCodepoint(0), false},
	},
	"xml/host.name?":                hostTextCases("", "a", "a:b", "1", "-a", "a-1.b", "é", "\ufffd", "a\ufffd", "a b", "xml"),
	"html/host.escape":              hostTextCases("", "&<>\"'\x00", "<a href=\"x\" title='y'>&amp;</a>", "\ufffd`="),
	"html/host.named_reference":     hostTextCases("", "amp", "amp;", "AMP", "ampx", "nLt", "nGt", "x", "#38", "é", "a b", "notit", "NotEqualTilde"),
	"html/host.unescape_references": hostTextCases("", "&", "&&", "&;", "&#", "&#1", "&#1;", "&#12", "&#x", "&#x1", "&#x1;", "&#xg", "&#x;", "&#X;", "&#;", "&#a", "&a", "&a;", "&notit;", "&notin;", "&ampamp;", "&amp;amp;", "&#x100000041;", "&#-1;", "&#é", "&é;", "&#1é"),
	"currency.currency_code_of": hostTextCases(
		"USD", "usd", "XTS:3", ":", "", "A:B:C", "é:2",
	),
}

var hostBase64 = []string{
	"", "=", "==", "===", "A", "A=", "A==", "A===", "AA", "AA=", "AA==", "AA===", "AAA", "AAA=", "AAA==", "AAAA", "AAAA=", "AAAAA", "AB==", "ABC=", "AA==AA==", "AA=A", "AA=\n=", "AA\n==", "AA==\n", "AA\r\n", "\n", "AA=\n", "A\nA=\n",
	"AA=\nA", "AAA=\nA", "A\n", "A\nA", "+/+/", "-_-_", "AA AA", "é", "AAA*", "\nAA=x=",
}

var hostURLs = []any{
	"", "/", "//", "///", "////a", "*", "#", "?", "?#", "http://", "http:", "http:/", "http:///", "http:////a", "http:a", "http://a", "http://a?", "http://a?#", "http://a#f%20g", "//a/b", "a:b", "./a:b", "a/b:c", "1:b", "http://a:b:c",
	"ftp://a:1:2", "mailto:a@b?c", "http://[::1]:80/", "http://[::1%2580]", "http://a/%2f/b", "http://a/(b)", "http://a/b c", "http://a\n", "\x7f", "http://a/%", "http://%", "http://a%zz", "http://u:p@h/", "http://u%3Ap@h", "cache_object:foo", "http://a/..//b",
	"http://www.example.com/a/b?q=1&r=2#top",
}

// hostStatuses is each status there could be, and some there could not.
func hostStatuses() [][]any {
	calls := hostEach(hostInts)
	for code := range int64(600) {
		calls = append(calls, []any{code})
	}
	return calls
}

// hostSuites is the number of each cipher suite Go names.
func hostSuites() [][]any {
	var calls [][]any
	for _, suite := range append(tls.CipherSuites(), tls.InsecureCipherSuites()...) {
		calls = append(calls, []any{int64(suite.ID)})
	}
	return calls
}

// hostEach is a call with each of xs, and with rest after it.
func hostEach(xs []any, rest ...any) [][]any {
	var out [][]any
	for _, x := range xs {
		out = append(out, append([]any{x}, rest...))
	}
	return out
}

func hostTextCases(texts ...string) [][]any {
	var out [][]any
	for _, s := range texts {
		out = append(out, []any{s})
	}
	return out
}

// hostJsonDepths is JSON nested deeply, closed and not, and one past what is
// read.
func hostJsonDepths() [][]any {
	open, objects := strings.Repeat("[", 10001), strings.Repeat("{\"a\":", 10001)
	return hostTextCases(open[:300]+strings.Repeat("]", 300), open[:300], open[:300]+"}", open[:9999], open[:10000], open, objects,
		strings.Repeat("{\"a\":", 200)+"1"+strings.Repeat("}", 200))
}

// hostJsonEdges is a mistake at each place near where the decoder's buffer
// ends.
func hostJsonEdges() [][]any {
	var texts []string
	for n := range 140 {
		pad := strings.Repeat("a", n)
		texts = append(texts, "[\""+pad+"\" x]", "[\""+pad+"\n\"]", strings.Repeat(" ", n)+"é", "[\""+pad, "[\""+pad+"\\u00", "[\""+pad+"\",tru", "[\""+pad+"\",1", strings.Repeat("\n", n)+"]")
	}
	return hostTextCases(texts...)
}
