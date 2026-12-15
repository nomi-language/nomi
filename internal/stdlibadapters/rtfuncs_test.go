package stdlibadapters

// THE RtFuncs SUITE: every generated adapter for an
// internal/stdlibbindings.RtFuncs row against the outcomes the VM's
// hand-written hosts recorded before they were deleted
// (testdata/rtfuncs.golden, 966 argument sets). The marshaler cannot be the
// reference for these rows: it carries neither rt.Option[int64], rt.Json nor
// rt.Decimal.
//
// Each argument set runs twice, once over records laid out in name order by
// rtbuild_test.go, as the records the recording was taken over were laid out
// (the adapters' by-name path), and once over records
// re-laid onto the adapters' own descriptors (the by-offset path), and both
// outcomes must be the recorded one. An outcome is a value in a canonical text stricter than
// rt.Equal (dynamic types, qualified record names, variants, fields by name,
// Float by bits), an rt trap's text, a panic's Go type and text, or a refusal.
// A trap is what the VM reports as a fault: the adapters for these rows let
// it unwind (stdlibbindings.Binding.PanicsPropagate) and the machine turns it
// into its fault at the call.
//
// Regenerating the recording is not a way to make this pass: it was taken
// from the hand-written hosts (commit "vm: record the hand-written hosts'
// outcomes"), which no longer exist. NOMI_UPDATE_HOST_GOLDEN rewrites it from
// the adapters, for a deliberate change of behavior.
//
// A line is
//
//	"<key>#<case index><argument text>"	"<outcome>"
//
// each half Go-quoted, so no line breaks inside one. A Context result is its
// deadline's remaining time rounded to the second; a result that depends on
// the clock (Instant.now, a fresh Supervisor) is recorded by shape.

import (
	"bytes"
	"compress/flate"
	"compress/gzip"
	"context"
	"fmt"
	"math"
	"os"
	"sort"
	"strconv"
	"strings"
	"testing"
	"time"

	"github.com/nomi-language/nomi/hostadapt"
	"github.com/nomi-language/nomi/internal/stdhash"
	"github.com/nomi-language/nomi/internal/stdlibbindings"
	"github.com/nomi-language/nomi/rt"
)

type hostOutcome struct {
	val   rt.Value
	fault string // an rt trap's text
	panic string // any other panic, "%T: %v"
	err   error  // an engine-level refusal
}

// classify runs call and sorts what it did into a hostOutcome.
func classify(call func() (rt.Value, error)) (out hostOutcome) {
	defer func() {
		if p := recover(); p != nil {
			if e, ok := p.(*rt.Error); ok {
				out = hostOutcome{fault: e.Error()}
				return
			}
			out = hostOutcome{panic: fmt.Sprintf("%T: %v", p, p)}
		}
	}()
	v, err := call()
	if err != nil {
		return hostOutcome{err: err}
	}
	return hostOutcome{val: v}
}

type hostCase struct {
	args      []any
	frame     *rt.Frame // nil: a plain frame
	shapeOnly bool
}

// idleSupervisor is a Supervisor with no work, spelled `Supervisor` in the
// recording's argument text, as the VM's IdleSupervisor was.
type idleSupervisor struct{ s rt.Supervisor }

func idleSupervisorValue() rt.Supervisor {
	fr := rt.EnterBoot(rt.NewFrame(context.Background()))
	return rt.SupervisorNewExact(fr, rt.SmallInt(1), rt.DefaultShutdownTimeout, rt.Restart{Tag: 1},
		rt.Backoff{Tag: 1, MaxRestarts: rt.SmallInt(rt.BackoffDefaultMaxRestarts), MaxElapsed: rt.BackoffDefaultMaxElapsed}, rt.GiveUp{Tag: 1})
}

type rtFuncsSuite struct {
	t       *testing.T
	table   map[string]hostadapt.Func
	byName  map[string]*rt.TypeDesc
	covered map[string]int
	golden  map[string]string
	lines   []string
	// regs is the adapters' register forms, each held to its adapter's
	// answer (sameRegs); regsChecked counts the argument sets.
	regs        map[string]hostadapt.Regs
	regsChecked int

	calls, values, faults, panics, refusals, fastRecords int
}

func newRtFuncsSuite(t *testing.T) *rtFuncsSuite {
	p := &rtFuncsSuite{
		t:       t,
		byName:  map[string]*rt.TypeDesc{},
		covered: map[string]int{},
		golden:  map[string]string{},
	}
	rb = newRecordBuilder()
	env := &hostadapt.Env{}
	var err error
	if p.table, err = Bind(env); err != nil {
		t.Fatalf("Bind: %v", err)
	}
	p.regs = regsTable(t)
	for _, spec := range Specs() {
		if spec.Kind == rt.KindStruct || spec.Kind == rt.KindDistinct {
			d, err := env.Desc(spec)
			if err != nil {
				t.Fatal(err)
			}
			p.byName[spec.Name] = d
		}
	}
	data, err := os.ReadFile(hostGoldenPath)
	if err != nil {
		t.Fatal(err)
	}
	for _, line := range strings.Split(strings.TrimSuffix(string(data), "\n"), "\n") {
		k, v, ok := strings.Cut(line, "\t")
		if !ok {
			t.Fatalf("%s: malformed line %q", hostGoldenPath, line)
		}
		key, err1 := strconv.Unquote(k)
		outcome, err2 := strconv.Unquote(v)
		if err1 != nil || err2 != nil {
			t.Fatalf("%s: malformed line %q", hostGoldenPath, line)
		}
		p.golden[key] = outcome
	}
	return p
}

// toRT is the value an adapter receives for a case operand.
func (p *rtFuncsSuite) toRT(a any) rt.Value {
	switch x := a.(type) {
	case idleSupervisor:
		return x.s
	default:
		return x
	}
}

// relayout rebuilds every struct and distinct record the adapters have a
// descriptor for onto that descriptor, so the adapter reads it by offset.
func (p *rtFuncsSuite) relayout(v rt.Value) rt.Value {
	x, ok := v.(*rt.Record)
	if !ok {
		return v
	}
	d, ok := p.byName[x.Desc.Name]
	if !ok || x.Desc.Kind == rt.KindEnum {
		return v
	}
	vals := make([]any, len(d.Fields))
	for k, f := range d.Fields {
		var fv rt.Value
		if f.Name == "" {
			fv = x.Field(k)
		} else {
			fv, _ = x.FieldNamed(f.Name)
		}
		vals[k] = p.relayout(fv)
	}
	return d.Make(vals...)
}

func (p *rtFuncsSuite) check(key string, c hostCase) {
	p.t.Helper()
	fn := p.table[key]
	if fn == nil {
		p.t.Fatalf("%s: no adapter", key)
	}
	fr := c.frame
	if fr == nil {
		fr = rt.NewFrame(context.Background())
	}
	line := fmt.Sprintf("%s#%d%s", key, p.covered[key], hostArgText(c.args))
	want, recorded := p.golden[line]
	if !recorded {
		p.t.Errorf("%s: no recorded outcome", line)
	}
	rtArgs := make([]rt.Value, len(c.args))
	laid := make([]rt.Value, len(c.args))
	for k, a := range c.args {
		rtArgs[k] = p.toRT(a)
		laid[k] = p.relayout(rtArgs[k])
	}
	var first string
	var whole hostOutcome
	for _, layout := range []string{"by name", "by offset"} {
		args := rtArgs
		if layout == "by offset" {
			args = laid
			for _, a := range args {
				if r, ok := a.(*rt.Record); ok && p.byName[r.Desc.Name] == r.Desc {
					p.fastRecords++
				}
			}
		}
		got := classify(func() (rt.Value, error) { return fn(fr, args) })
		p.calls++
		text := goldenOutcome(got, c.shapeOnly)
		if layout == "by name" {
			first, whole = text, got
		}
		if recorded && text != want {
			p.t.Errorf("%s [%s]:\n  recorded %s\n  adapter  %s", line, layout, want, text)
			continue
		}
		switch {
		case got.fault != "":
			p.faults++
		case got.panic != "":
			p.panics++
		case got.err != nil:
			p.refusals++
		default:
			p.values++
		}
	}
	if sameRegs(p.t, line, p.regs[key], whole, func(s *hostadapt.Slots) (bool, error) {
		return p.regs[key].Fn(fr, s)
	}, rtArgs, c.shapeOnly) {
		p.regsChecked++
	}
	p.lines = append(p.lines, strconv.Quote(line)+"\t"+strconv.Quote(first))
	p.covered[key]++
}

func hostArgText(args []any) string {
	parts := make([]string, len(args))
	for k, a := range args {
		switch x := a.(type) {
		case rt.Context:
			parts[k] = "<context>"
		case rt.Supervisor:
			parts[k] = "<supervisor>"
		case idleSupervisor:
			parts[k] = "Supervisor"
		default:
			parts[k] = rt.RowText(x)
		}
	}
	return "(" + strings.Join(parts, ", ") + ")"
}

// --- argument sets -------------------------------------------------------------

func hInt(n int64) any { return n }

// hBig is an Int past int64's range, in base 10.
func hBig(text string) any {
	v, ok := rt.ParseIntValue(text)
	if !ok {
		panic("not an Int: " + text)
	}
	return v
}
func hFloat(x float64) any { return x }
func hStr(s string) any    { return s }
func hBytes(s string) any  { return rt.Bytes(s) }

// gzipOf is text compressed with gzip: std::compress::host.decode's input.
func gzipOf(text string) string {
	var out bytes.Buffer
	gz := gzip.NewWriter(&out)
	_, _ = gz.Write([]byte(text))
	_ = gz.Close()
	return out.String()
}

// rawOf is text compressed as raw deflate.
func rawOf(text string) string {
	var out bytes.Buffer
	fw, _ := flate.NewWriter(&out, flate.DefaultCompression)
	_, _ = fw.Write([]byte(text))
	_ = fw.Close()
	return out.String()
}

func hByte(b byte) any { return rt.Byte(b) }
func hDur(n int64) any { return rb.Distinct("duration.Duration", n) }

// hBigDur is a Duration past int64 nanoseconds, which crosses into Go
// saturated (hostadapt.DurationNanos).
func hBigDur(text string) any { return rb.Distinct("duration.Duration", hBig(text)) }
func hCodepoint(n int64) any  { return rb.Distinct("code_points.Codepoint", n) }
func hDecimal(t *testing.T, text string) any {
	d, err := rt.ParseDecimal(text)
	if err != nil {
		t.Fatal(err)
	}
	return d
}
func hVariant(enum, variant string, payload any) any {
	if payload == nil {
		return rb.Variant(enum, variant)
	}
	return rb.Variant(enum, variant, payload)
}

func unary(xs ...any) []hostCase {
	out := make([]hostCase, len(xs))
	for k, x := range xs {
		out[k] = hostCase{args: []any{x}}
	}
	return out
}

func pairs(xs ...any) []hostCase {
	var out []hostCase
	for _, x := range xs {
		for _, y := range xs {
			out = append(out, hostCase{args: []any{x, y}})
		}
	}
	return out
}

func cases(argLists ...[]any) []hostCase {
	out := make([]hostCase, len(argLists))
	for k, a := range argLists {
		out[k] = hostCase{args: a}
	}
	return out
}

func args(v ...any) []any { return v }

func (p *rtFuncsSuite) scalarCases() map[string][]hostCase {
	t := p.t
	texts := []string{"", "a", "héllo", "  padded\t\n", "🙂x", "ÅNGSTRÖM", "ǅ", " 42 ", "42", "-9223372036854775808",
		"9223372036854775808", "12a", "+7", "e\u0301", "0x10", "٣"}
	strList := func(xs ...string) any {
		items := make([]any, len(xs))
		for k, x := range xs {
			items[k] = hStr(x)
		}
		return rtList(items...)
	}
	urlTexts := []string{"https://ann:pw@example.com:8080/a%20b?q=1#top", "/rel/x?y", "mailto:ann@example.com", "http://[::1]:80/a%2Fb", "file:///etc", "https://example.com/?"}
	var urlParse []hostCase
	var urlParts []any
	for _, text := range urlTexts {
		urlParse = append(urlParse, hostCase{args: []any{hStr(text), false}}, hostCase{args: []any{hStr(text), true}})
		parts := rt.URLParse(text, false)
		var items []string
		for l := parts.Ok; l != nil; l = l.Tail {
			items = append(items, l.Head)
		}
		urlParts = append(urlParts, strList(items...))
	}
	urlParse = append(urlParse, hostCase{args: []any{hStr("http://[::1]:namedport"), false}}, hostCase{args: []any{hStr("%zz"), false}})
	queries := []any{hStr(""), hStr("a=1&b=2&a=3"), hStr("q=tea+cake&x"), hStr("a=1;b=2"), hStr("a=%zz&b=2")}
	strs := make([]any, len(texts))
	for k, x := range texts {
		strs[k] = hStr(x)
	}
	// Case tests: no cased letter, all upper or lower with punctuation, mixed,
	// and a title-case letter beside upper and lower ones.
	inCase := append([]any{}, strs...)
	for _, x := range []string{"1, 2, 3", "WHAT'S UP?", "what's up?", "Hello", "Aǅ", "aǅ", "ÜMLÄÜTS!", "Жж"} {
		inCase = append(inCase, hStr(x))
	}
	stringPairs := cases(
		args(hStr(""), hStr("")), args(hStr("hello"), hStr("ll")), args(hStr("hello"), hStr("he")),
		args(hStr("hello"), hStr("lo")), args(hStr("abc"), hStr("")), args(hStr(""), hStr("a")),
		args(hStr("a,b,,c"), hStr(",")), args(hStr("héllo"), hStr("é")), args(hStr("b"), hStr("a")),
		args(hStr("a"), hStr("ab")), args(hStr("é"), hStr("z")), args(hStr("🙂🙂"), hStr("🙂")),
	)
	// needlePairs are stringPairs in a Matcher row's order, the needle
	// first and the text second.
	needlePairs := make([]hostCase, len(stringPairs))
	for i, c := range stringPairs {
		needlePairs[i] = hostCase{args: args(c.args[1], c.args[0])}
	}
	wordsAndLines := unary(hStr(""), hStr("   "), hStr("  1   2\t3 \n"), hStr("café 🙂ok"), hStr("a\u00a0b\u3000c"),
		hStr("a\nb\r\nc\n"), hStr("a\n\nb"), hStr("\n"), hStr("a\rb"), hStr("x\r"), hStr("é\n🙂"))
	segmented := unary(hStr(""), hStr("Hi, you! isn't 3.14"), hStr("One. Two?  Three"), hStr("日本語のテキスト"),
		hStr("é 👩‍💻 🇯🇵\ta"), hStr("a\n\nb\n"))
	var wraps []hostCase
	for _, c := range segmented {
		for _, w := range []any{hInt(1), hInt(4), hInt(10), hBig("18446744073709551616")} {
			wraps = append(wraps, hostCase{args: args(c.args[0], w)})
		}
	}
	ints := []any{hInt(0), hInt(1), hInt(-1), hInt(255), hInt(1 << 40), hInt(math.MaxInt64), hInt(math.MinInt64)}
	floats := []any{hFloat(0), hFloat(math.Copysign(0, -1)), hFloat(1.5), hFloat(-2.5), hFloat(2.5), hFloat(0.5),
		hFloat(-0.4), hFloat(1e21), hFloat(1e-7), hFloat(0.1 + 0.2), hFloat(math.Inf(1)), hFloat(math.Inf(-1)),
		hFloat(math.NaN()), hFloat(9.3e18), hFloat(-9.3e18), hFloat(9.2e18), hFloat(-9.223372036854775808e18)}
	blobs := []any{hBytes(""), hBytes("\x00"), hBytes("ab"), hBytes("\xff\xfe"), hBytes("héllo")}
	var at, slice, bslice, holds, padded []hostCase
	for _, b := range blobs {
		padded = append(padded, hostCase{args: args(b, true)}, hostCase{args: args(b, false)})
		for _, x := range []byte{0, 0x61, 0xfe, 0xff} {
			holds = append(holds, hostCase{args: args(b, hByte(x))})
		}
		for _, n := range []int64{-1, 0, 1, 4, 100} {
			at = append(at, hostCase{args: args(b, hInt(n))})
		}
		for _, se := range [][2]int64{{0, 0}, {0, 2}, {1, 100}, {-3, 1}, {3, 1}} {
			bslice = append(bslice, hostCase{args: args(b, hInt(se[0]), hInt(se[1]))})
		}
	}
	for _, s := range []string{"héllo", "abc", "🙂🙂", "e\u0301x", ""} {
		for _, se := range [][2]int64{{0, 0}, {1, 3}, {-1, 10}, {2, 1}, {0, 1}} {
			slice = append(slice, hostCase{args: args(hStr(s), hInt(se[0]), hInt(se[1]))})
		}
	}
	decimals := []any{hDecimal(t, "1.50"), hDecimal(t, "1.5"), hDecimal(t, "-0.00"), hDecimal(t, "0"),
		hDecimal(t, "123456789012345678901234.5"), hDecimal(t, "0.001"), hDecimal(t, "-7")}
	// A Duration is an Int of any size: past int64 the hours are big.
	durationNanos := []any{hInt(0), hInt(1), hInt(1_500_000), hInt(-3_600_000_000_000), hInt(90 * int64(time.Minute)),
		hInt(math.MaxInt64), hInt(math.MinInt64), hBig("9223372036854775808"), hBig("-36000000000000000000000000001")}
	// ASCII upper, lower, digit and space; Latin-1 É, é and U+00A0; Cyrillic
	// Ж and ж; 中; title-case ǅ; U+0301 COMBINING ACUTE ACCENT; U+3000; full-width
	// １; Arabic-Indic ٣; 🙂; then for the general categories ! + $ « © ½ Ⅻ,
	// U+2028 LINE SEPARATOR, U+0085 and U+200B ZERO WIDTH SPACE (Cf).
	classified := []any{hCodepoint('A'), hCodepoint('a'), hCodepoint('7'), hCodepoint(' '), hCodepoint('\t'),
		hCodepoint(0xC9), hCodepoint(0xE9), hCodepoint(0xA0), hCodepoint(0x416), hCodepoint(0x436),
		hCodepoint(0x4E2D), hCodepoint(0x1C5), hCodepoint(0x301), hCodepoint(0x3000), hCodepoint(0xFF11),
		hCodepoint(0x663), hCodepoint(0x1F642), hCodepoint('!'), hCodepoint('+'), hCodepoint('$'),
		hCodepoint(0xAB), hCodepoint(0xA9), hCodepoint(0xBD), hCodepoint(0x216B), hCodepoint(0x2028),
		hCodepoint(0x85), hCodepoint(0x200B)}

	c := map[string][]hostCase{
		"strings.String.contained_in?": needlePairs,
		"strings.String.prefix_of?":    needlePairs,
		"strings.String.suffix_of?":    needlePairs,
		"strings.String.find_all_in":   needlePairs,
		"strings.string_compare":       stringPairs,
		"strings.String.split_in":      needlePairs,
		"strings.String.words":         wordsAndLines,
		"strings.String.lines":         wordsAndLines,
		"strings.String.word_segments": segmented,
		"strings.String.sentences":     segmented,
		"strings.String.display_width": segmented,
		"strings.String.wrap":          wraps,
		"strings.String.uppercase":     unary(strs...),
		"strings.String.lowercase":     unary(strs...),
		"strings.String.upper?":        unary(inCase...),
		"strings.String.lower?":        unary(inCase...),
		"strings.String.trim":          unary(strs...),
		"strings.String.hash":          unary(strs...),
		"strings.String.to_int":        unary(strs...),
		"strings.String.to_float":      unary(append(strs, hStr("19.99"), hStr("-2.5e3"), hStr(".5"), hStr("5."), hStr("1e400"), hStr("1e-400"), hStr("1_0.5"), hStr("NaN"), hStr("Inf"), hStr("1,5"))...),
		"strings.String.length":        unary(strs...),
		"strings.String.reverse":       unary(strs...),
		"strings.String.to_codepoints": unary(strs...),
		"strings.String.to_bytes":      unary(strs...),
		"strings.String.slice":         slice,
		"strings.String.replace_in":    cases(args(hStr("-"), hStr("a-b-c"), hStr("+")), args(hStr(""), hStr("aaa"), hStr("x")), args(hStr(""), hStr(""), hStr("y")), args(hStr("l"), hStr("héllo"), hStr("L"))),
		"int.Int.to_byte":              unary(hInt(-1), hInt(0), hInt(255), hInt(256), hInt(math.MinInt64), hBig("18446744073709551616")),
		"bytes.Byte.to_int":            unary(hByte(0), hByte(127), hByte(255)),
		"iter.as_count":                unary(hInt(0), hInt(3), hInt(math.MaxInt64), hBig("18446744073709551616")),
		// A type parameter crosses as the machine's own value, untouched:
		// a word, a string, a float, a list and a variant come back as
		// they went.
		"testing.last_or": cases(args(rtList(hInt(1), hInt(2)), hInt(0)), args(rtList(), hStr("none")),
			args(rtList(hStr("a"), hStr("b")), hStr("")), args(rtList(hFloat(1.5)), hFloat(0)),
			args(rtList(rtList(hInt(1)), rtList()), rtList()),
			args(rtList(hVariant("option.Option", "Some", hInt(3))), hVariant("option.Option", "Some", hInt(0)))),
		"bytes.Bytes.length":              unary(blobs...),
		"bytes.Bytes.to_string":           unary(blobs...),
		"bytes.Bytes.get":                 at,
		"bytes.Bytes.slice":               bslice,
		"bytes.Bytes.concat":              pairs(blobs...),
		"bytes.bytes_compare":             pairs(blobs...),
		"bytes.Bytes.contains?":           holds,
		"hash.equal_in_constant_time?":    pairs(blobs...),
		"base64.standard":                 padded,
		"base64.url_safe":                 padded,
		"base64.decode":                   unary(hStr(""), hStr("Zm9vYmE="), hStr("Zm9vYmE"), hStr("+/+/"), hStr("-_-_"), hStr("Zm9v!mE="), hStr("Zg="), hStr("Zm9v\nYmFy")),
		"base64.decode_url":               unary(hStr(""), hStr("Zm9vYmE="), hStr("Zm9vYmE"), hStr("+/+/"), hStr("-_-_"), hStr("Zg")),
		"hex.encode":                      unary(blobs...),
		"hex.decode":                      unary(hStr(""), hStr("666F6f"), hStr("666f6"), hStr("66g6"), hStr("zz"), hStr("6é")),
		"hex.decode_bytes":                unary(hBytes(""), hBytes("666F6f"), hBytes("666f6"), hBytes("66g6"), hBytes("6\xff")),
		"base64.decode_bytes":             unary(hBytes(""), hBytes("Zm9vYmE="), hBytes("Zm9vYmE"), hBytes("-_-_"), hBytes("Z\xff")),
		"base64.decode_url_bytes":         unary(hBytes(""), hBytes("Zm9vYmE"), hBytes("+/+/"), hBytes("-_-_")),
		"html/host.escape":                unary(append(strs, hStr(`<a href="x">it's & co</a>`))...),
		"html/host.filter_url":            unary(hStr("https://example.com/a"), hStr("/posts/1"), hStr("mailto:a@b.c"), hStr("javascript:alert(1)"), hStr(" javascript:x"), hStr("a/b:c")),
		"html/host.escape_url_path":       unary(append(strs, hStr("script:alert(1)"), hStr("a b/c"))...),
		"html/host.unescape_references":   unary(append(strs, hStr("caf&eacute; &#233; &#xE9; &amp &copy2 &notit; &#0; &#x80; &#x; &nLt; &zzz;"))...),
		"html/host.named_reference":       unary(hStr("eacute"), hStr("amp"), hStr("fjlig"), hStr("nLt"), hStr("notit"), hStr("AMP;"), hStr(""), hStr("#65"), hStr("zzz")),
		"url/host.escape_query":           unary(strs...),
		"url/host.escape_path_segment":    unary(strs...),
		"url/host.unescape_query":         unary(hStr("tea+%26+cake"), hStr("caf%C3%A9"), hStr("100%"), hStr("%FF"), hStr("%zz"), hStr("a%2Fb")),
		"url/host.unescape_path_segment":  unary(hStr("tea%20&%20cake"), hStr("a+b"), hStr("100%"), hStr("%FF"), hStr("%zz")),
		"url/host.parse_parts":            urlParse,
		"url/host.format_parts":           unary(urlParts...),
		"url/host.redacted_parts":         unary(urlParts...),
		"url/host.escaped_path_parts":     unary(urlParts...),
		"url/host.escaped_fragment_parts": unary(urlParts...),
		"url/host.request_uri_parts":      unary(urlParts...),
		"url/host.hostname_parts":         unary(urlParts...),
		"url/host.port_parts":             unary(urlParts...),
		"url/host.resolve_parts":          pairs(urlParts...),
		"url/host.join_path_parts":        []hostCase{{args: []any{urlParts[0], strList("x", "a/b", "..")}}, {args: []any{urlParts[1], strList()}}},
		"url/host.escape_fragment":        unary(strs...),
		"url/host.query_pairs":            unary(queries...),
		"url/host.query_error":            unary(queries...),
		"http/host.canonical_key":         unary(hStr("content-type"), hStr("X-REQUEST-ID"), hStr("bad key"), hStr("")),
		"http/host.check_pattern":         unary(hStr("GET /users/{id}"), hStr("/a/{x}/{x}"), hStr("/f/{rest...}/x"), hStr("GET users"), hStr("")),
		"http/host.status_text":           unary(hInt(200), hInt(404), hInt(418), hInt(599), hInt(0)),
		"http/host.ws_accept_key":         unary(hStr("dGhlIHNhbXBsZSBub25jZQ=="), hStr("")),
		"http/host.ws_valid_key?":         unary(hStr("dGhlIHNhbXBsZSBub25jZQ=="), hStr("c2hvcnQ="), hStr("not base64")),
		"http/host.ws_deflate_response": unary(rtList(), rtList(hStr("permessage-deflate; client_max_window_bits")),
			rtList(hStr("permessage-deflate; server_max_window_bits=10"), hStr("permessage-deflate")),
			rtList(hStr("permessage-deflate; mystery"))),
		"http/host.file_content_disposition": pairs(hStr("doc"), hStr("a \"b\".txt")),
		"path/host.clean":                    unary(hStr("a/./b/../c"), hStr("a//b/"), hStr("../../a"), hStr("/../a"), hStr("a/.."), hStr(""), hStr("/"), hStr("./")),
		"path/host.join":                     unary(strList("data", "log.txt"), strList("data/", "/log.txt"), strList("", "a"), strList("/", "etc"), strList("", ""), strList()),
		"path/host.base":                     unary(hStr("data/log.txt"), hStr("data/"), hStr("/"), hStr(""), hStr("a/.."), hStr("//")),
		"path/host.dir":                      unary(hStr("a/b"), hStr("/etc"), hStr("log.txt"), hStr("/"), hStr("."), hStr("../a")),
		"mail/host.quoted_printable":         unary(hStr("a=b ö"), hStr("end \nnext"), hStr(strings.Repeat("x", 80)), hStr("a\r\nb\rc"), hStr("tail\t"), hStr("")),
		"mail/host.date":                     unary(hInt(1793638245_000000000), hInt(951782400_000000000), hInt(0), hInt(-1), hBig("1180591620717411303424")),
		"http/host.headers_wire":             cases(args(strList("b", "2", "a", "1", "B", "3"), strList()), args(strList("x", " a\r\nb ", "y", "1"), strList("Y")), args(strList(), strList())),
		"http/host.parse_http_version":       unary(hStr("HTTP/1.1"), hStr("HTTP/2.0"), hStr("HTTP/1.-1"), hStr("HTTP/10.0"), hStr("http/1.1"), hStr("")),
		"http/host.basic_auth":               unary(hStr("Basic YW5uOnB3"), hStr("basic YW5uOnB3OmV4dHJh"), hStr("Bearer x"), hStr("Basic !!"), hStr("Basic /w=="), hStr("")),
		"http/host.add_cookie":               cases(args(hStr(""), strList("a", "1")), args(hStr("a=1"), strList("b", "x y")), args(hStr(""), strList("c", "q\"uote;"))),
		"http/host.cross_origin_check": cases(
			args(hStr("GET"), hStr("a.example"), strList("Sec-Fetch-Site", "cross-site"), strList()),
			args(hStr("POST"), hStr("a.example"), strList("Sec-Fetch-Site", "same-origin"), strList()),
			args(hStr("POST"), hStr("a.example"), strList("Sec-Fetch-Site", "cross-site", "Origin", "https://b.example"), strList()),
			args(hStr("POST"), hStr("a.example"), strList("Sec-Fetch-Site", "cross-site", "Origin", "https://b.example"), strList("https://b.example")),
			args(hStr("POST"), hStr("a.example"), strList("Origin", "https://a.example"), strList()),
			args(hStr("POST"), hStr("a.example"), strList("Origin", "https://b.example"), strList()),
			args(hStr("POST"), hStr("a.example"), strList("Sec-Fetch-Site", "", "Origin", ""), strList()),
		),
		"url/host.query_encode":              unary(strList(), strList("b", "x y", "a", "1", "b", "&"), strList("odd")),
		"int.Int.to_string":                  unary(ints...),
		"int.Int.to_float":                   unary(ints...),
		"averageable.int_ratio_to_float":     cases(args(hInt(7), hInt(3)), args(hInt(-1), hInt(2)), args(hInt(0), hInt(5)), args(hInt(math.MaxInt64), hInt(3)), args(hBig("1000000000000000000000000000001"), hInt(1)), args(hBig("9007199254740993"), hInt(1)), args(hBig("3"), hBig("18446744073709551616")), args(hBig("-1"+strings.Repeat("0", 400)), hInt(3)), args(hInt(1), hInt(0))),
		"int.Int.bit_count":                  unary(ints...),
		"int.Int.bit_length":                 unary(ints...),
		"int.Int.wrapping_add":               pairs(ints...),
		"int.Int.wrapping_sub":               pairs(ints...),
		"int.Int.wrapping_mul":               pairs(ints...),
		"float.Float.to_string":              unary(floats...),
		"float.Float.nan?":                   unary(floats...),
		"float.Float.floor":                  unary(floats...),
		"float.Float.ceil":                   unary(floats...),
		"float.Float.trunc":                  unary(floats...),
		"float.Float.to_int":                 unary(floats...),
		"float.Float.to_bits":                unary(floats...),
		"float.Float.nan":                    cases(args()),
		"float.Float.positive_infinity":      cases(args()),
		"float.Float.negative_infinity":      cases(args()),
		"decimal.Decimal.to_string":          unary(decimals...),
		"decimal.Decimal.hash":               unary(decimals...),
		"decimal.Decimal.equal?":             pairs(decimals...),
		"decimal.Decimal.compare":            pairs(decimals...),
		"duration.render_nanos":              unary(durationNanos...),
		"int.Int.to_codepoint":               unary(hInt(-1), hInt(0), hInt(65), hInt(0xD7FF), hInt(0xD800), hInt(0xDFFF), hInt(0xE000), hInt(0x10FFFF), hInt(0x110000), hInt(math.MinInt64)),
		"code_points.Codepoint.to_string":    unary(hCodepoint(65), hCodepoint(0x1F642), hCodepoint(0xE9), hCodepoint(0)),
		"code_points.Codepoint.letter?":      unary(classified...),
		"code_points.Codepoint.whitespace?":  unary(classified...),
		"code_points.Codepoint.upper?":       unary(classified...),
		"code_points.Codepoint.lower?":       unary(classified...),
		"code_points.Codepoint.title?":       unary(classified...),
		"code_points.Codepoint.mark?":        unary(classified...),
		"code_points.Codepoint.number?":      unary(classified...),
		"code_points.Codepoint.punctuation?": unary(classified...),
		"code_points.Codepoint.symbol?":      unary(classified...),
		"code_points.Codepoint.separator?":   unary(classified...),
		"code_points.Codepoint.control?":     unary(classified...),
		"instant.Instant.now":                {{args: args(), shapeOnly: true}},
		"instant.Monotonic.now":              {{args: args(), shapeOnly: true}},
	}
	return c
}

// jsonCases decodes texts, and encodes the trees the decoder builds (the
// json.Json.decode adapter's, whose outcomes are recorded here too, rebuilt
// as another producer lays them out) plus hand-built ones decode cannot
// produce.
func (p *rtFuncsSuite) jsonCases() map[string][]hostCase {
	texts := []string{`{"b":[1,2.5,"x",null,true],"a":{"z":false,"y":[]}}`, `[]`, `{}`, `"é\n\"\\"`, `-0`, `0.1`,
		`9223372036854775808`, `1e400`, `{`, `[1,]`, `1 2`, `""`, `"\ud800"`, `nul`, `{"a":1,"a":2}`, ` [ [ [ ] ] ] `}
	var decode, encode []hostCase
	for _, s := range texts {
		decode = append(decode, hostCase{args: args(hStr(s))})
		res, err := p.table["json.Json.decode"](rt.NewFrame(context.Background()), []rt.Value{s})
		if err != nil {
			p.t.Fatal(err)
		}
		if r := res.(*rt.Record); r.Variant().Name == "Ok" {
			encode = append(encode, hostCase{args: args(rb.Restyle(r.Field(0)))})
		}
	}
	j := func(variant string, payload any) any { return hVariant("json.Json", variant, payload) }
	for _, v := range []any{
		j("Float", hFloat(36.0)), j("Float", hFloat(math.Copysign(0, -1))), j("Float", hFloat(math.NaN())),
		j("Float", hFloat(math.Inf(1))), j("Int", hInt(math.MinInt64)), j("String", hStr("<tab>\t</tab>")),
		j("Bool", hVariant("bool.Bool", "False", nil)), j("Null", nil),
		j("Arr", rtList(j("Null", nil), j("Arr", rtList()))),
	} {
		encode = append(encode, hostCase{args: args(v)})
	}
	return map[string][]hostCase{"json.Json.decode": decode, "json.Json.encode": encode}
}

// concurrencyCases exercise the five hosts that act on a frame or a
// runtime handle.
func (p *rtFuncsSuite) concurrencyCases() map[string][]hostCase {
	boot := rt.EnterBoot(rt.NewFrame(context.Background()))
	canceledCtx, cancel := context.WithCancel(context.Background())
	cancel()
	canceled := rt.NewFrame(canceledCtx)

	root := rt.ContextRoot()
	bounded := rt.ContextWithTimeout(rt.ContextRoot(), rt.Duration(time.Hour))

	restart := func(v string) any { return hVariant("supervisors.Restart", v, nil) }
	giveUp := func(v string) any { return hVariant("supervisors.GiveUp", v, nil) }
	exponential := func(n int64, d int64) any {
		return rb.FieldVariant("supervisors.Backoff", "Exponential", "max_restarts", hInt(n), "max_elapsed", hDur(d))
	}
	// A Backoff record naming a variant std does not declare: the adapter
	// refuses it rather than reading a tag it has no Go value for.
	undeclared := hVariant("supervisors.Backoff", "Linear", nil)
	good := func(limit int64, timeout int64, r, g string) []any {
		return args(hInt(limit), hDur(timeout), restart(r), exponential(10, int64(15*time.Minute)), giveUp(g))
	}

	// A supervisor with a task still running, so a bounded flush times out.
	busy := rt.SupervisorNewExact(boot, rt.SmallInt(1), rt.DefaultShutdownTimeout, rt.Restart{Tag: rt.TagTemporary},
		rt.Backoff{Tag: rt.TagExponential, MaxRestarts: rt.SmallInt(1), MaxElapsed: rt.Duration(time.Minute)}, rt.GiveUp{Tag: rt.TagReport})
	release := make(chan struct{})
	rt.SupervisorSpawn(boot, rt.Site{}, busy, func(*rt.Frame) rt.Unit { <-release; return rt.Unit{} })
	p.t.Cleanup(func() {
		close(release)
		rt.SupervisorFlushBounded(rt.NewFrame(context.Background()), busy, rt.Wait{Tag: rt.TagForever})
	})
	// A canceled TASK frame: timer.sleep on it unwinds the task with rt's
	// cancellation panic rather than trapping, and both sides must let that
	// panic through untouched.
	taskFrame := make(chan *rt.Frame)
	finish := make(chan struct{})
	holder := rt.SupervisorNewExact(boot, rt.SmallInt(1), rt.DefaultShutdownTimeout, rt.Restart{Tag: rt.TagTemporary},
		rt.Backoff{Tag: rt.TagExponential, MaxRestarts: rt.SmallInt(1), MaxElapsed: rt.Duration(time.Minute)}, rt.GiveUp{Tag: rt.TagReport})
	task := rt.SupervisorSpawn(boot, rt.Site{}, holder, func(fr *rt.Frame) rt.Unit {
		taskFrame <- fr
		<-finish
		return rt.Unit{}
	})
	inTask := <-taskFrame
	rt.TaskCancel(task)
	p.t.Cleanup(func() {
		close(finish)
		rt.SupervisorFlushBounded(rt.NewFrame(context.Background()), holder, rt.Wait{Tag: rt.TagForever})
	})
	idle := idleSupervisor{idleSupervisorValue()}
	wait := func(v string, payload any) any { return hVariant("supervisors.Wait", v, payload) }

	return map[string][]hostCase{
		"timer.sleep": {
			{args: args(hDur(0))}, {args: args(hDur(int64(time.Millisecond)))}, {args: args(hDur(-5))},
			{args: args(hDur(int64(time.Hour))), frame: canceled},
			{args: args(hDur(int64(time.Hour))), frame: inTask},
			{args: args(hBigDur("-100000000000000000000000000000"))},
			{args: args(hBigDur("100000000000000000000000000000")), frame: canceled},
		},
		// No case drains the process's supervisors, so each sleep that
		// ends answers True.
		"timer.slept?": {
			{args: args(hDur(0))}, {args: args(hDur(int64(time.Millisecond)))}, {args: args(hDur(-5))},
			{args: args(hDur(int64(time.Hour))), frame: canceled},
			{args: args(hDur(int64(time.Hour))), frame: inTask},
			{args: args(hBigDur("-100000000000000000000000000000"))},
		},
		"context.Context.root": cases(args()),
		"context.Context.with_timeout": cases(
			args(root, hDur(int64(time.Second))), args(root, hDur(0)), args(root, hDur(-1)),
			args(bounded, hDur(int64(2*time.Hour))), args(bounded, hDur(int64(time.Minute))),
			args(root, hBigDur("-100000000000000000000000000000")),
		),
		"supervisors.Supervisor.new_exact": {
			{args: good(1, 0, "Temporary", "Report"), frame: boot, shapeOnly: true},
			{args: good(4, int64(time.Second), "Transient", "Exit"), frame: boot, shapeOnly: true},
			{args: good(2, 5, "Permanent", "Report"), frame: boot, shapeOnly: true},
			{args: good(1, -1, "Temporary", "Report"), frame: boot},
			{args: good(1, 0, "Temporary", "Report")}, // not in boot
			{args: args(hInt(1), hDur(0), restart("Temporary"), undeclared, giveUp("Report")), frame: boot},
		},
		"supervisors.Supervisor.flush_bounded": {
			{args: args(idle, wait("Forever", nil))},
			{args: args(idle, wait("UpTo", hDur(int64(time.Millisecond))))},
			{args: args(busy, wait("UpTo", hDur(int64(time.Millisecond))))},
			{args: args(busy, wait("UpTo", hDur(0)))},
		},
		"supervisors.Supervisor.unfinished": cases(args(idle), args(busy)),
	}
}

func TestRtFuncs_AdaptersReproduceTheRecordedHosts(t *testing.T) {
	p := newRtFuncsSuite(t)
	all := map[string][]hostCase{}
	for _, part := range []map[string][]hostCase{p.scalarCases(), p.jsonCases(), p.concurrencyCases(), cryptoCases(), bytePrimitiveCases()} {
		for k, v := range part {
			all[k] = v
		}
	}
	keys := make([]string, 0, len(all))
	for k := range all {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	for _, k := range keys {
		for _, c := range all[k] {
			p.check(k, c)
		}
	}
	if os.Getenv("NOMI_UPDATE_HOST_GOLDEN") != "" {
		if err := os.WriteFile(hostGoldenPath, []byte(strings.Join(p.lines, "\n")+"\n"), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	if len(p.lines) != len(p.golden) {
		t.Errorf("%d argument sets ran and %s records %d", len(p.lines), hostGoldenPath, len(p.golden))
	}
	if p.regsChecked == 0 {
		t.Errorf("no argument set reached a register form; the comparison has stopped reaching them")
	}

	// The rows that joined the table after the hand-written hosts were deleted
	// have no recorded outcomes. AssertionFailure.format is held to
	// rt.FormatNomiAssertionFailure over the machine's own values (internal/vm's
	// TestHostCall_AssertionFailureFormatReadsTheMachinesValues); the rest to
	// testdata/builtins.golden (builtins_parity_test.go).
	elsewhere := map[string]bool{"assertions.AssertionFailure.format": true}
	for k := range builtinCheckedRows {
		elsewhere[k] = true
	}
	for k := range contextCheckedRows {
		elsewhere[k] = true
	}
	// std/http/host's client crossings answer a network; internal/stdhttp's
	// TestClient_* run each against a local server through a Nomi program.
	for _, k := range []string{"new_client", "default_client", "close_idle", "send", "status", "protocol",
		"headers", "trailers", "body_bytes", "body_reader", "close_body", "content_length",
		"transfer_encoding", "closes?", "uncompressed?", "final_url"} {
		elsewhere["http/host."+k] = true
	}
	// Its server crossings answer requests a client sends; TestServer_* run
	// each through a Nomi program serving on 127.0.0.1.
	for _, k := range []string{"listen", "address", "next", "shutdown", "in_method", "in_host",
		"in_remote", "in_target", "in_protocol", "in_headers", "in_trailers", "in_content_length",
		"in_transfer_encoding", "in_close?", "in_body", "respond", "produce", "finish", "answered_already?",
		"detect_content_type", "new_mux", "route", "answer_content", "answer_redirect", "format_time",
		"parse_time", "limit_body", "read_at_most", "cookie_text", "cookie_valid", "parse_cookie", "parse_set_cookie",
		"new_jar", "jar_cookies", "jar_set", "with_jar"} {
		elsewhere["http/host."+k] = true
	}
	// Its multipart crossings cross lists of Bytes, which this table's
	// operands do not build; std/http's attached tests and TestClient_Multipart*
	// run each through Nomi programs.
	for _, k := range []string{"parse_multipart", "encode_multipart"} {
		elsewhere["http/host."+k] = true
	}
	// Its TLS and TCP crossings for std/tls and std/net open sockets and run
	// handshakes; TestTLS_HTTPSAndTCPEndToEnd runs each through a Nomi
	// program on 127.0.0.1 with a certificate made for the test, and
	// TestTLS_ChannelBindingsAgreeOnBothSides the channel bindings.
	for _, k := range []string{"listen_tls", "with_tls", "certificate_from_pem", "certificate_load", "certificate_info",
		"tls_config", "tls_with_certificate", "cipher_suites", "cipher_suite_name", "dial_with", "tls_dial", "tls_client",
		"tls_server", "conn_reader", "conn_writer", "conn_close", "conn_close_write", "conn_local", "conn_remote",
		"conn_deadline", "tls_state_parts", "tls_verify_hostname",
		"net_listen_with", "tls_listen", "net_listener_address", "net_accept", "net_listener_close",
		"net_listener_deadline", "conn_close_read", "conn_no_delay", "conn_linger", "conn_keep_alive",
		"conn_multipath?", "pipe", "split_host_port", "join_host_port", "lookup", "test_certificate",
		"tls_export_keying_material", "tls_server_end_point"} {
		elsewhere["http/host."+k] = true
	}
	// Its datagram crossings for std/udp, and the socket options std/net
	// and std/udp share, open sockets; TestDatagram_* run each through Nomi
	// programs on 127.0.0.1 and over Unix sockets.
	for _, k := range []string{"udp_bind", "udp_dial", "udp_receive", "udp_send", "udp_address",
		"socket_set", "socket_get", "socket_group", "socket_multicast_interface"} {
		elsewhere["http/host."+k] = true
	}
	// The sockets a process was started with are wrapped once for the
	// process; TestInheritedSockets_* (cmd/nomi) pass a child `nomi` real
	// sockets as systemd does, and std/net's and std/udp's attached tests
	// read the empty lists of a process started with none.
	for _, k := range []string{"inherited_listeners", "inherited_sockets"} {
		elsewhere["http/host."+k] = true
	}
	// The hooks Go calls into a program, the TLS state a request or
	// response carries, upgrades and the tracer need a server, a handshake
	// or a request in flight; TestHooks_RunOnTheWaitingTask runs each
	// through a Nomi program on 127.0.0.1.
	for _, k := range []string{"hello_parts", "hello_supports", "tls_wrap_listener", "in_local", "in_tls",
		"extend_read_deadline", "upgrade", "exchange_tls", "new_tracer", "tracer_events"} {
		elsewhere["http/host."+k] = true
	}
	// The wire crossings read and write a program's Reader and Writer and
	// hold Go messages and multipart readers in handles;
	// TestWire_RoundTrips and std/http's attached tests run each through
	// Nomi programs.
	for _, k := range []string{"wire_read_request", "wire_read_response", "wire_parts", "wire_body", "wire_request",
		"wire_response", "chunked_reader", "chunked_writer", "multipart_reader", "next_part", "part_headers",
		"part_reader", "part_form_name", "part_file_name", "multipart_write", "close_connections"} {
		elsewhere["http/host."+k] = true
	}
	// std/websocket's crossings hold a connection in a handle and need a
	// peer; internal/websocket's tests run the protocol, and std/websocket's
	// attached tests and TestWebSocket_EndToEnd run each row through Nomi
	// programs, over a pipe and on 127.0.0.1 with and without TLS.
	for _, k := range []string{"ws_open", "ws_connect", "ws_protocol", "ws_id", "ws_receive", "ws_send",
		"ws_ping", "ws_close", "ws_pipe"} {
		elsewhere["http/host."+k] = true
	}
	// std/embed/host's read and sum answer from the machine's table of
	// embedded files, which a program's `embed` fills; vmrunner's
	// TestOpenImageAt_StartingReadsTheCodeAndAFileOnlyWhenRead, cmd/nomi's
	// embed tests and the embedded_files corpus case run them through Nomi
	// programs.
	elsewhere["embed/host.read"] = true
	elsewhere["embed/host.sum"] = true
	// std/csv/host's and std/xml/host's readers hold a Go reader over a
	// Reader in a handle, or read text whole; TestRtFuncs_CsvAndXmlReaders
	// runs each row, and
	// std/csv's and std/xml's attached tests run them through Nomi programs.
	for _, k := range []string{"csv/host.open", "csv/host.next", "csv/host.line", "csv/host.stopped",
		"csv/host.message", "csv/host.failure", "csv/host.decode", "csv/host.encode", "xml/host.open", "xml/host.next",
		"xml/host.current", "xml/host.decode", "xml/host.stopped", "xml/host.message", "xml/host.failure",
		"xml/host.escape_text", "xml/host.escape_attribute", "xml/host.name?"} {
		elsewhere[k] = true
	}
	// std/actors/host's slot rows hold a slot between calls;
	// TestRtFuncs_ReplySlots runs each row, and std/actors' attached tests
	// run them through Nomi programs.
	for _, k := range []string{"new", "answer?", "refuse", "wait?", "value", "withdraw?"} {
		elsewhere["actors/host.Slot."+k] = true
	}
	// std/streams/host's queue rows hold a queue between calls;
	// TestRtFuncs_StreamQueues runs each row, and std/streams' attached
	// tests run them through Nomi programs.
	for _, k := range []string{"new", "put?", "take", "close", "closed?", "closer"} {
		elsewhere["streams/host.Queue."+k] = true
	}
	// std/tasks' Closer row hooks a close into the program's drain;
	// rt's TestDeadlock_AChannelTheDrainClosesIsNotReported holds it, and
	// std/actors' tests run it under a supervisor.
	elsewhere["tasks.Closer.close_on_drain"] = true
	// std/signals/host's rows catch the process's signals and answer by
	// the system; rt's TestSignal* hold the feed, and cmd/nomi's
	// TestSignals_* run both through programs sent real signals.
	elsewhere["signals/host.subscribe"] = true
	elsewhere["signals/host.unsupported"] = true
	// Its inbox rows hold an inbox between calls; TestRtFuncs_ActorInboxes
	// runs each row, and std/actors' attached tests run them through Nomi
	// programs.
	for _, k := range []string{"new", "put?", "put_now", "put_after", "hand_back", "take", "close", "closer"} {
		elsewhere["actors/host.Inbox."+k] = true
	}
	// std/wasm/host's rows hold a compiled module and an instance in
	// handles, and its memory rows need a Nomi import to be handed the
	// memory; TestRtFuncs_WasmModules runs the module and instance rows,
	// and internal/stdwasm's tests and std/wasm's attached tests run each
	// row over committed modules.
	for _, k := range []string{"compile", "run", "run_on", "instantiate", "call", "read", "write", "size", "drop",
		"memory_read", "memory_write", "memory_size"} {
		elsewhere["wasm/host."+k] = true
	}
	var missing []string
	for _, b := range stdlibbindings.RtFuncs() {
		if p.covered[b.Name] == 0 && !elsewhere[b.Name] {
			missing = append(missing, b.Name)
		}
	}
	if len(missing) > 0 {
		t.Errorf("%d binding(s) have no case: %s", len(missing), strings.Join(missing, ", "))
	}
	t.Logf("%d of %d RtFuncs rows covered here, %d argument sets, %d adapter calls: %d recorded values, "+
		"%d recorded fault texts, %d recorded panics, %d recorded refusals; %d record operands read by offset",
		len(p.covered), len(stdlibbindings.RtFuncs()), len(p.lines), p.calls, p.values, p.faults, p.panics, p.refusals, p.fastRecords)
	if p.faults == 0 || p.panics == 0 || p.refusals == 0 || p.fastRecords == 0 {
		t.Errorf("a population is empty (faults %d, panics %d, refusals %d, by-offset records %d); "+
			"the comparison has stopped reaching it", p.faults, p.panics, p.refusals, p.fastRecords)
	}
}

const hostGoldenPath = "testdata/rtfuncs.golden"

// funcsOutcome is a Funcs row's outcome. Those adapters recover a failure
// into their error, whose text is part of the outcome.
func funcsOutcome(o hostOutcome, shapeOnly bool) string {
	if o.err != nil {
		return "error " + o.err.Error()
	}
	return goldenOutcome(o, shapeOnly)
}

func goldenOutcome(o hostOutcome, shapeOnly bool) string {
	switch {
	case o.fault != "":
		return "fault " + o.fault
	case o.panic != "":
		return "panic " + o.panic
	case o.err != nil:
		return "refusal"
	}
	return "value " + canonText(o.val, shapeOnly)
}

// canonText is v's canonical text. shapeOnly prints the types of scalars
// without their values, for a result that depends on the clock.
func canonText(v rt.Value, shapeOnly bool) string {
	scalar := func(kind, text string) string {
		if shapeOnly {
			return kind
		}
		return kind + "(" + text + ")"
	}
	switch x := v.(type) {
	case int64:
		return scalar("Int", fmt.Sprint(x))
	case *rt.BigInt:
		return scalar("Int", x.String())
	case float64:
		if math.IsNaN(x) {
			return scalar("Float", "NaN")
		}
		return scalar("Float", fmt.Sprintf("%#x", math.Float64bits(x)))
	case bool:
		return scalar("Bool", fmt.Sprint(x))
	case string:
		return scalar("String", fmt.Sprintf("%q", x))
	case rt.Byte:
		return scalar("Byte", fmt.Sprint(uint8(x)))
	case rt.Bytes:
		return scalar("Bytes", fmt.Sprintf("%q", string(x)))
	case rt.Decimal:
		return scalar("Decimal", rt.DecimalToString(x))
	case rt.Unit:
		return "Unit"
	case *rt.Record:
		var b strings.Builder
		fmt.Fprintf(&b, "%s/%d", x.Desc.Name, x.Desc.Kind)
		if x.Desc.Kind == rt.KindEnum {
			b.WriteString("." + x.Variant().Name)
		}
		l := x.Layout()
		var parts []string
		for k, f := range l.Fields {
			if f.Name == "" {
				parts = append(parts, fmt.Sprintf("%d=%s", k, canonText(x.Field(k), shapeOnly)))
				continue
			}
			fv, _ := x.FieldNamed(f.Name)
			parts = append(parts, f.Name+"="+canonText(fv, shapeOnly))
		}
		sort.Strings(parts)
		b.WriteString("{" + strings.Join(parts, ", ") + "}")
		return b.String()
	case *rt.List[any]:
		var parts []string
		for n := x; n != nil; n = n.Tail {
			parts = append(parts, canonText(n.Head, shapeOnly))
		}
		return "[" + strings.Join(parts, ", ") + "]"
	case rt.Map[any, any]:
		var parts []string
		for _, e := range rt.MapEntries(x) {
			parts = append(parts, canonText(e.Key, shapeOnly)+"=>"+canonText(e.Val, shapeOnly))
		}
		return "{" + strings.Join(parts, ", ") + "}"
	case rt.Context:
		left := rt.ContextDeadlineRemaining(x)
		if left.Tag != rt.TagSome {
			return "Context(no deadline)"
		}
		// A deadline 30 seconds or more away is written to the nearest
		// minute, in seconds: a fixture's context (the suite's hour-long
		// `bounded`) was made before the case runs, and a slow run spends
		// seconds of it first.
		d := time.Duration(left.Some)
		unit := time.Second
		if d >= 30*time.Second {
			unit = time.Minute
		}
		return fmt.Sprintf("Context(deadline in %ds)", int64(d.Round(unit)/time.Second))
	case rt.Dynamic:
		// %#v spells each Go shape, so an int64 and a float64 differ, and it
		// prints a map's keys sorted.
		return fmt.Sprintf("Dynamic(%#v)", x.Inner)
	case rt.Supervisor:
		return "Supervisor"
	case rt.BytesBuilder:
		return scalar("Builder", fmt.Sprintf("%q", string(rt.BytesBuilderToBytes(x))))
	case rt.Hasher:
		// What it would finish as: its state is opaque.
		return scalar("Hasher", fmt.Sprintf("%x", string(stdhash.HasherFinish(x))))
	case rt.HostHandle:
		// The handle's Go type, not its contents: a fresh handle is a new
		// pointer.
		return fmt.Sprintf("Handle(%s %T)", x.TypeName, x.Value)
	}
	return fmt.Sprintf("%T", v)
}
