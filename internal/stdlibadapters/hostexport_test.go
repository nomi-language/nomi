package stdlibadapters

import (
	"bufio"
	"context"
	"encoding/json"
	"fmt"
	"maps"
	"math"
	"math/big"
	"math/rand"
	"os"
	"reflect"
	"slices"
	"strings"
	"testing"
	"unicode"
	"unicode/utf8"

	"github.com/nomi-language/nomi/hostadapt"
	"github.com/nomi-language/nomi/internal/stdlibbindings"
	"github.com/nomi-language/nomi/rt"
)

// hostPrefixes is what the functions the Rust engine answers are named
// after: a module of std, or a type of its calendar. The functions of
// DateTime are left out, since each reads the time zones' rules.
var hostPrefixes = []string{
	"strings", "int", "float", "decimal", "code_points", "bytes", "duration", "angle", "json", "random", "currency",
	"calendar", "Date", "Time", "NaiveDateTime", "OffsetDateTime", "url/host",
}

// TestHostExport writes what the host functions of hostPrefixes answer, for
// the Rust engine's to answer the same (rust/nomi-host/tests/cases.rs). It
// runs only when NOMI_HOST_EXPORT names the file to write, an absolute path.
// Each call goes through the adapter the VM calls. It logs each function it
// leaves out, with the reason: it reads locale data or the time zones' rules,
// it acts outside the machine, or it takes or answers a value the cases
// cannot hold.
//
// A line is one JSON object: the function's name, its arguments, and either
// what it answers or the text of its fault.
//
//	{"name":"int.Int.gcd","args":["i12","i8"],"want":"i4"}
//	{"name":"int.Int.sqrt","args":["i-1"],"fault":"Int.sqrt: negative number -1"}
//
// hostText says how a value is written. The functions come from the binding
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

	locale := stdlibbindings.LocaleParts()
	counts := map[string]int{}
	functions := map[string]int{}
	for _, b := range slices.Concat(stdlibbindings.RtFuncs(), stdlibbindings.Funcs()) {
		prefix, _, _ := strings.Cut(b.Name, ".")
		if !slices.Contains(hostPrefixes, prefix) {
			continue
		}
		kinds, reason := hostKinds(reflect.TypeOf(b.Fn))
		if _, reads := locale[b.Name]; reads {
			reason = "it reads locale data"
		}
		if strings.HasPrefix(b.Name, "calendar.zoned_") && b.Name != "calendar.zoned_add_nanos" {
			reason = "it reads the time zones' rules"
		}
		if !b.Pure {
			reason = "it has an effect"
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
	t.Logf("%d cases; check them with NOMI_HOST_CASES=%s cargo test --manifest-path rust/Cargo.toml -p nomi-host", total, path)
}

type hostExport struct {
	t     *testing.T
	table map[string]hostadapt.Func
	rnd   *rand.Rand
	enc   *json.Encoder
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
		line.Args = append(line.Args, hostText(x.t, a))
	}
	got := classify(func() (rt.Value, error) {
		return x.table[name](rt.NewFrame(context.Background()), args)
	})
	switch {
	case got.err != nil || got.panic != "":
		x.t.Fatalf("%s(%s): %v %s", name, strings.Join(line.Args, ", "), got.err, got.panic)
	case got.fault != "":
		line.Fault = got.fault
	default:
		line.Want = hostText(x.t, got.val)
	}
	if err := x.enc.Encode(line); err != nil {
		x.t.Fatal(err)
	}
}

// hostText is a value's text: a letter for its type, then an Int in base 10,
// a Float as the hexadecimal digits of its bits, a Decimal as mantissa@scale,
// a Byte in base 10, and a String or a Bytes as its octets in hexadecimal. A
// record is its type's name, its variant's after a "#", and what it holds, a
// struct's fields with their names. A list is in brackets and a Map in braces. A
// String that is not UTF-8, which the Rust engine has none of, is "s?".
func hostText(t *testing.T, v rt.Value) string {
	joined := func(items []string) string { return strings.Join(items, ",") }
	switch v := v.(type) {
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
		return fmt.Sprintf("s%x", v)
	case rt.Bytes:
		return fmt.Sprintf("b%x", string(v))
	case *rt.List[any]:
		var items []string
		for cell := v; cell != nil; cell = cell.Tail {
			items = append(items, hostText(t, cell.Head))
		}
		return "[" + joined(items) + "]"
	case rt.Map[any, any]:
		var items []string
		for _, e := range rt.MapEntries(v) {
			items = append(items, hostText(t, e.Key)+":"+hostText(t, e.Val))
		}
		return "{" + joined(items) + "}"
	case *rt.Record:
		name := v.Desc.Name
		if v.Desc.Kind == rt.KindEnum {
			name += "#" + v.Variant().Name
		}
		var items []string
		for i, f := range v.Layout().Fields {
			item := hostText(t, v.Field(i))
			if v.Desc.Kind == rt.KindStruct {
				item = f.Name + "=" + item
			}
			items = append(items, item)
		}
		return "r" + name + "(" + joined(items) + ")"
	}
	t.Fatalf("no text for a %T", v)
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
	hostFields     = reflect.TypeFor[[]int64]()
)

// hostKind reports whether a value of type k is made only of the scalars, the
// lists, the tuples, the Options, the Results and the types of std the cases
// can hold.
func hostKind(k reflect.Type) bool {
	switch k {
	case hostInt, hostSmallInt, hostFloat, hostString, hostByte, hostBytes, hostDecimal, hostCodepoint,
		hostRounding, hostNormalForm, hostBool, hostDate, hostTime, hostNaive, hostOffset, hostZoned, hostJson, hostFields,
		reflect.TypeFor[rt.Ordering](), reflect.TypeFor[rt.JsonDecodeError](),
		reflect.TypeFor[rt.CalendarDateResult](), reflect.TypeFor[rt.CalendarTimeResult](),
		reflect.TypeFor[rt.CalendarNaiveResult](), reflect.TypeFor[rt.CalendarOffsetResult](),
		reflect.TypeFor[rt.CalendarZonedResult]():
		return true
	}
	name, _, _ := strings.Cut(k.Name(), "[")
	switch {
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
// hostCases, and then its own when it has some here, and a sample of each
// parameter's values otherwise.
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
	}
	// What a function with its own algorithm here and there needs beyond a
	// sample: every code point, and more Floats.
	perCodepoint := strings.HasPrefix(name, "code_points.") || slices.Contains([]string{
		"strings.String.uppercase", "strings.String.lowercase", "strings.String.word_segments",
		"strings.String.sentences", "strings.String.display_width", "strings.String.wrap",
		"strings.String.normalize",
	}, name)
	n := calls
	switch {
	case (strings.HasPrefix(name, "float.Float.") || strings.HasPrefix(name, "angle.")) && len(kinds) > 0:
		n = 12000
	case perCodepoint || len(kinds) > 1 || own[name] != nil:
		n = 3000
	}
	return func(yield func([]any) bool) {
		if len(kinds) == 0 {
			yield(nil)
			return
		}
		for _, args := range hostCases[name] {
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
		return hostText(x.t, x.int())[1:]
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
	v, err := x.table[name](rt.NewFrame(context.Background()), args)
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
			if got.Variant().Name == "Ok" && !strings.Contains(hostText(x.t, got), "s?") {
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
	"currency.currency_code_of": hostTextCases(
		"USD", "usd", "XTS:3", ":", "", "A:B:C", "é:2",
	),
}

var hostURLs = []any{
	"", "/", "//", "///", "////a", "*", "#", "?", "?#", "http://", "http:", "http:/", "http:///", "http:////a", "http:a", "http://a", "http://a?", "http://a?#", "http://a#f%20g", "//a/b", "a:b", "./a:b", "a/b:c", "1:b", "http://a:b:c",
	"ftp://a:1:2", "mailto:a@b?c", "http://[::1]:80/", "http://[::1%2580]", "http://a/%2f/b", "http://a/(b)", "http://a/b c", "http://a\n", "\x7f", "http://a/%", "http://%", "http://a%zz", "http://u:p@h/", "http://u%3Ap@h", "cache_object:foo", "http://a/..//b",
	"http://www.example.com/a/b?q=1&r=2#top",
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
