package analysis_test

import (
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// The `option_from` the compiler provides for a type with a rule in its chain
// (spec §4 *Validated types*) builds a value of the type from something
// else. For an opaque type that is construction,
// private to its defining file, as its call form is (spec §4 *Opaque distinct types*). An opaque enum has no rule and
// so no provided conversion.

// conversionsModule declares an opaque type over a subtype (Uid), an opaque
// validated type (Pct), an opaque validated struct (Span), a validated type
// that is not opaque (Open), and an opaque validated type whose file writes
// an `impl OptionFrom<Celsius>` of its own beside the provided one (Kelvin).
// Its own functions call each provided conversion.
const conversionsModule = `pub opaque type Uid PositiveInt end

pub opaque type Pct Int
    when fn n -> n >= 0 and n <= 100
end

pub opaque struct Span
    low: Int
    high: Int
    when fn s -> s.low <= s.high
end

pub type Open Int
    when fn n -> n >= 0
end

pub type Celsius Float
    when fn c -> c >= -273.15
end

pub opaque type Kelvin Float
    when fn k -> k >= 0.0
end

impl OptionFrom<Celsius> for Kelvin
    fn option_from(Celsius(c)) -> Option<Kelvin>
        Kelvin.option_from(c + 273.15)
    end
end

pub fn uid(n: Int) -> Option<Uid>
    Uid.option_from(n)
end

pub fn pct(n: Int) -> Option<Pct>
    Pct.option_from(n)
end

pub fn clamped(n: Int) -> Pct
    must Pct.option_from(if n < 0 then 0 else if n > 100 then 100 else n)
end

pub fn span(low: Int, high: Int) -> Option<Span>
    Span.option_from({low:, high:})
end
`

// checkConversions checks the program of conversionsModule as `ids` and
// files, entered at entry, and answers every file's diagnostics.
func checkConversions(t *testing.T, entry string, files map[string]string) []analysis.TypeError {
	t.Helper()
	texts := map[string]string{"ids": conversionsModule}
	for k, v := range files {
		texts[k] = v
	}
	p := newManager().CheckProgram("/nomi-opaque-conversions", entry, texts)
	var out []analysis.TypeError
	for _, key := range p.Keys() {
		out = append(out, p.Errors[key]...)
	}
	return out
}

// opaqueHome is the file an opaque type of these tests is declared in, as
// an error names it: std's Codepoint in its file, every other in ids.
func opaqueHome(typ string) string {
	if typ == "Codepoint" {
		return "`code_points.nomi`"
	}
	return "`ids.nomi`"
}

func diagList(errs []analysis.TypeError) string {
	var b strings.Builder
	for _, e := range errs {
		fmt.Fprintf(&b, "\n  %d:%d %s", e.Line, e.Col, e.Message)
	}
	return b.String()
}

// TestOpaqueConversion_RefusedOutsideTheDefiningFile: each provided
// conversion of an opaque type, called, named as a value, captured, or
// chosen among the type's `OptionFrom` impls, is an error
// outside the type's file, a test file beside it included, at the
// function's name, coded as opaque construction.
func TestOpaqueConversion_RefusedOutsideTheDefiningFile(t *testing.T) {
	cases := []struct {
		name, body, typ, member string
		col                     int
	}{
		{"a type over a subtype", "    dbg Uid.option_from(5)\n", "Uid", "option_from", 13},
		{"a validated type", "    dbg Pct.option_from(5)\n", "Pct", "option_from", 13},
		{"a validated struct", "    dbg Span.option_from({low: 1, high: 2})\n", "Span", "option_from", 14},
		{"a function value", "    f = Pct.option_from\n    dbg f(5)\n", "Pct", "option_from", 13},
		{"a capture", "    f = &Pct.option_from(&1)\n    dbg f(5)\n", "Pct", "option_from", 14},
		{"chosen among the impls", "    dbg Kelvin.option_from(20.0)\n", "Kelvin", "option_from", 16},
		{"a std type", "    dbg Codepoint.option_from(65)\n", "Codepoint", "option_from", 19},
	}
	for _, tc := range cases {
		for _, entry := range []string{"main", "ids_test"} {
			t.Run(tc.name+" in "+entry, func(t *testing.T) {
				errs := checkConversions(t, entry, map[string]string{
					entry: "import ids.{Uid, Pct, Span, Kelvin}\n\nfn main()\n" + tc.body + "end\n",
				})
				want := fmt.Sprintf("`%s.%s` constructs the opaque type '%s', whose construction is private to %s — use an exported constructor function", tc.typ, tc.member, tc.typ, opaqueHome(tc.typ))
				var found []analysis.TypeError
				for _, e := range errs {
					if e.Message == want {
						found = append(found, e)
					}
				}
				if len(found) != 1 {
					t.Fatalf("want one error %q, got:%s", want, diagList(errs))
				}
				if e := found[0]; e.Line != 4 || e.Col != tc.col || e.Code != analysis.OpaqueConstructionCode || len(e.Args) != 1 || e.Args[0] != tc.typ {
					t.Fatalf("the error is at %d:%d with code %q %v, want 4:%d with %q [%s]", e.Line, e.Col, e.Code, e.Args, tc.col, analysis.OpaqueConstructionCode, tc.typ)
				}
			})
		}
	}
}

// TestOpaqueConversion_AdmittedWhereConstructionIs: the provided
// conversions of an opaque type are callable in its own file (the module's
// functions); an `option_from` the type's file writes
// itself is its public function; and a validated type that is not opaque
// keeps its `option_from` public.
func TestOpaqueConversion_AdmittedWhereConstructionIs(t *testing.T) {
	errs := checkConversions(t, "main", map[string]string{
		"main": `import ids.{self, Pct, Kelvin, Celsius, Open}

fn main()
    dbg ids.pct(5)
    dbg ids.uid(5)
    dbg ids.clamped(500)
    dbg ids.span(1, 2)
    dbg Kelvin.option_from(Celsius(20.0))
    dbg Open.option_from(5)
    f = Open.option_from
    dbg f(5)
    q: Option<Open> = OptionFrom.option_from(7)
    dbg q
    p: Option<Pct> = ids.pct(1)
    dbg p
end
`,
	})
	if len(errs) > 0 {
		t.Fatalf("the conversions are refused where they are allowed:%s", diagList(errs))
	}
}

// genericModule makes a value through a bound on `OptionFrom`, and holds an
// impl whose `where` needs it.
const genericModule = `import ids.Celsius

pub fn make<T>(n: Int) -> Option<T> where T: OptionFrom<Int>
    T.option_from(n)
end

pub fn from_float<T>(x: Float) -> Option<T> where T: OptionFrom<Float>
    T.option_from(x)
end

pub fn from_celsius<T>(c: Celsius) -> Option<T> where T: OptionFrom<Celsius>
    T.option_from(c)
end

pub interface Maker
    fn build(x: self, n: Int) -> Int
end

pub struct Box<T>
    v: T
end

impl Maker for Box<T> where T: OptionFrom<Int>
    fn build(_box: Box<T>, n: Int) -> Int
        if T.option_from(n) is Some(_) then 1 else 0
    end
end
`

// TestOpaqueConversion_ProvidedImplMeetsNoBoundOutside: outside an opaque
// type's file, the `OptionFrom` impl the compiler provides for it does not
// count toward a bound, at a generic call, an explicit type argument, a
// generic function value, an impl's `where`, a conversion to an `OptionFrom`
// value and a call through `OptionFrom`. Each is the missing-impl error with
// the reason, coded as opaque construction. An `OptionFrom` impl the type's
// file writes itself meets a bound everywhere.
func TestOpaqueConversion_ProvidedImplMeetsNoBoundOutside(t *testing.T) {
	bound := func(typ, iface string) string {
		return fmt.Sprintf("%s does not implement %s (required by `where T: %s`)", typ, iface, iface)
	}
	cases := []struct {
		name, body, typ, want string
		col                   int
	}{
		{"a bound the expected type solves", "    q: Option<Pct> = gen.make(5)\n    dbg q\n", "Pct", bound("Pct", "OptionFrom<Int>"), 22},
		{"an explicit type argument", "    dbg gen.make<Uid>(5)\n", "Uid", bound("Uid", "OptionFrom<Int>"), 9},
		{"a std type", "    dbg gen.make<Codepoint>(65)\n", "Codepoint", bound("Codepoint", "OptionFrom<Int>"), 9},
		{"a generic function value", "    f: (Int) -> Option<Pct> = gen.make\n    dbg f(5)\n", "Pct", bound("Pct", "OptionFrom<Int>"), 34},
		{"a type with an OptionFrom of its own", "    dbg gen.from_float<Kelvin>(1.0)\n", "Kelvin", bound("Kelvin", "OptionFrom<Float>"), 9},
		{"an impl's where", "    dbg gen.Maker.build(gen.Box{v: must ids.pct(5)}, 7)\n", "Pct", "no impl of `OptionFrom` for `Pct` (required by the call `gen.Maker.build`)", 24},
		{"an OptionFrom value", "    dbg take(must ids.pct(5))\n", "Pct", "no impl of `OptionFrom` for `Pct` (required by parameter `x` of `take`)", 26},
		{"a call through OptionFrom", "    q: Option<Pct> = OptionFrom.option_from(7)\n    dbg q\n", "Pct", "no impl of `OptionFrom` for `Pct` (required by the call `OptionFrom.option_from`)", 44},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			errs := checkConversions(t, "main", map[string]string{
				"gen":  genericModule,
				"main": "import\n    ids.{self, Uid, Pct, Kelvin}\n    gen\nend\n\nfn take(x: OptionFrom<Int>) -> Int\n    dbg x\n    1\nend\n\nfn main()\n" + tc.body + "end\n",
			})
			var found, others []analysis.TypeError
			for _, e := range errs {
				switch {
				case e.Message == tc.want:
					found = append(found, e)
				case e.Code != analysis.UnusedImportCode:
					// Each case imports what every case uses.
					others = append(others, e)
				}
			}
			if len(found) != 1 || len(others) != 0 {
				t.Fatalf("want the one error %q, got:%s", tc.want, diagList(errs))
			}
			e := found[0]
			if e.Line != 12 || e.Col != tc.col || e.Code != analysis.OpaqueConstructionCode || len(e.Args) != 1 || e.Args[0] != tc.typ {
				t.Fatalf("the error is at %d:%d with code %q %v, want 12:%d with %q [%s]", e.Line, e.Col, e.Code, e.Args, tc.col, analysis.OpaqueConstructionCode, tc.typ)
			}
			if len(e.Hints) == 0 || !strings.Contains(e.Hints[len(e.Hints)-1], "'"+tc.typ+"' is opaque, and its construction is private to "+opaqueHome(tc.typ)+":") {
				t.Fatalf("the error's help %q does not say why", e.Hints)
			}
		})
	}
}

// TestOpaqueConversion_ProvidedImplMeetsBoundsInside: in an opaque type's
// file, the `OptionFrom` impl the compiler provides for
// it meets a bound, a generic one another file declares included; and a
// `OptionFrom` impl the type's file writes itself meets a bound outside.
func TestOpaqueConversion_ProvidedImplMeetsBoundsInside(t *testing.T) {
	inside := conversionsModule + `
pub fn made(n: Int) -> Option<Pct>
    gen.make(n)
end

pub fn built(n: Int) -> Int
    gen.Maker.build(gen.Box{v: Pct(5)}, n)
end
`
	p := newManager().CheckProgram("/nomi-opaque-conversions", "main", map[string]string{
		"ids": "import gen\n\n" + inside,
		"gen": genericModule,
		"main": `import
    ids.{self, Celsius, Kelvin}
    gen
end

fn main()
    dbg ids.made(5)
    dbg ids.built(5)
    k: Option<Kelvin> = gen.from_celsius(Celsius(20.0))
    dbg k
end
`,
	})
	var errs []analysis.TypeError
	for _, key := range p.Keys() {
		errs = append(errs, p.Errors[key]...)
	}
	if len(errs) > 0 {
		t.Fatalf("the provided impls are refused where construction is allowed:%s", diagList(errs))
	}
}
