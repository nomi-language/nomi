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

// TestHostExport writes what the host functions of std's strings, int,
// float, decimal, code_points and bytes answer, for the Rust engine's to
// answer the same (rust/nomi-host/tests/cases.rs). It runs only when
// NOMI_HOST_EXPORT names the file to write, an absolute path. Each call goes
// through the adapter the VM calls.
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
		if !slices.Contains([]string{"strings", "int", "float", "decimal", "code_points", "bytes"}, prefix) {
			continue
		}
		kinds, reason := hostKinds(reflect.TypeOf(b.Fn))
		if _, reads := locale[b.Name]; reads {
			reason = "it reads locale data"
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
// record is its type's name and its variant's, and what it holds. A list is
// in brackets.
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
		return fmt.Sprintf("s%x", v)
	case rt.Bytes:
		return fmt.Sprintf("b%x", string(v))
	case *rt.List[any]:
		var items []string
		for cell := v; cell != nil; cell = cell.Tail {
			items = append(items, hostText(t, cell.Head))
		}
		return "[" + joined(items) + "]"
	case *rt.Record:
		name := v.Desc.Name
		if v.Desc.Kind == rt.KindEnum {
			name += "." + v.Variant().Name
		}
		var items []string
		for i := range v.Layout().Fields {
			items = append(items, hostText(t, v.Field(i)))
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
)

// hostKind reports whether a value of type k is made only of the scalars, the
// lists, the tuples, the Options and the Results the cases can hold.
func hostKind(k reflect.Type) bool {
	switch k {
	case hostInt, hostSmallInt, hostFloat, hostString, hostByte, hostBytes, hostDecimal, hostCodepoint,
		hostRounding, hostNormalForm, reflect.TypeFor[bool](), reflect.TypeFor[rt.Ordering]():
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

// hostArgs is the argument lists a function is called with: its own when it
// has some here, and a sample of each parameter's values otherwise.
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
	case strings.HasPrefix(name, "float.Float.") && len(kinds) > 0:
		n = 12000
	case perCodepoint || len(kinds) > 1:
		n = 3000
	}
	return func(yield func([]any) bool) {
		if len(kinds) == 0 {
			yield(nil)
			return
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
			return x.around(before[0].(string))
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
