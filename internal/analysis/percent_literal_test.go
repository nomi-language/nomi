package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// A percent literal is a Decimal, and a Float where one is expected, in every
// position a number literal takes its type from and beside an operand:
// beside a Float value or a float literal it is a Float, beside a Decimal
// value, a decimal literal or an integer literal a Decimal, and the integer
// literal beside it a Decimal too.
func TestPercentLiteralTakesItsTypeFromItsPosition(t *testing.T) {
	F, D := analysis.TypeFloat, analysis.TypeDecimal
	type types = map[string]analysis.Type
	cases := []struct {
		name, src string
		want      types
	}{
		{"nothing expected", "fn f() -> Decimal\n  x = 250%\n  x\nend\n", types{"250%": D}},
		{"binding", "fn f() -> Float\n  x: Float = 50%\n  x\nend\n", types{"50%": F}},
		{"decimal binding", "fn f() -> Decimal\n  x: Decimal = 50%\n  x\nend\n", types{"50%": D}},
		{"once", "once rate: Float = 4%\n\nfn f() -> Float\n  rate\nend\n", types{"4%": F}},
		{"argument", "fn take(x: Float) -> Float\n  x\nend\n\nfn f() -> Float\n  take(30%)\nend\n", types{"30%": F}},
		{"default", "fn f(x: Float = 150%) -> Float\n  x\nend\n", types{"150%": F}},
		{"struct field", "struct P\n  x: Float\n  d: Decimal\nend\n\nfn f() -> P\n  P{x: 10%, d: 20%}\nend\n", types{"10%": F, "20%": D}},
		{"result", "fn f() -> Float\n  7%\nend\n", types{"7%": F}},
		{"list element", "fn f() -> List<Float>\n  [1%, 2%]\nend\n", types{"1%": F, "2%": F}},
		{"generic payload", "fn f() -> Option<Float>\n  Some(5%)\nend\n", types{"5%": F}},
		{"explicit type argument", "fn same<T>(a: T) -> T\n  a\nend\n\nfn f() -> Float\n  same<Float>(2%)\nend\n", types{"2%": F}},
		{"branches", "fn f(c: Bool) -> Float\n  if c then 25% else 75%\nend\n", types{"25%": F, "75%": F}},
		{"float pattern", "fn f(x: Float) -> Int\n  case x\n    50% -> 1\n    _ -> 2\n  end\nend\n", types{"50%": F}},
		{"beside a Float value, right", "fn f(width: Float) -> Float\n  width * 50%\nend\n", types{"50%": F}},
		{"beside a Float value, left", "fn f(width: Float) -> Float\n  50% * width\nend\n", types{"50%": F}},
		{"beside a Decimal value, right", "fn f(price: Decimal) -> Decimal\n  price * 15%\nend\n", types{"15%": D}},
		{"beside a Decimal value, left", "fn f(price: Decimal) -> Decimal\n  15% * price\nend\n", types{"15%": D}},
		{"beside a float literal where a Float is expected", "fn f() -> Float\n  2.5 * 40%\nend\n", types{"2.5": F, "40%": F}},
		{"beside a float literal", "fn f() -> Decimal\n  x = 2.5 * 40%\n  x\nend\n", types{"2.5": D, "40%": D}},
		{"beside a decimal literal", "fn f() -> Decimal\n  2.5d * 40%\nend\n", types{"2.5d": D, "40%": D}},
		{"beside an integer literal", "fn f() -> Decimal\n  x = 2 * 40%\n  x\nend\n", types{"2": D, "40%": D}},
		{"literal arithmetic where a Float is expected", "fn f() -> Float\n  2 * 40%\nend\n", types{"2": F, "40%": F}},
		{"compared with a Float", "fn f?(x: Float) -> Bool\n  x == 50%\nend\n", types{"50%": F}},
		{"compared with a Decimal", "fn f?(d: Decimal) -> Bool\n  50% < d\nend\n", types{"50%": D}},
		{"float subtype", "fn f() -> PositiveFloat\n  p: PositiveFloat = 50%\n  p\nend\n", types{"50%": F}},
		{"decimal subtype", "fn f() -> PositiveDecimal\n  q: PositiveDecimal = 50%\n  q\nend\n", types{"50%": D}},
		{"negated", "fn f() -> Float\n  -50%\nend\n", types{"50%": F}},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			fa, errs := checkSourceWithStdlib(c.src)
			expectNoStdlibErrors(t, errs)
			got := numberLiteralTypes(t, fa)
			for text, want := range c.want {
				if got[text] != want {
					t.Errorf("`%s` is %v, want %v", text, got[text], want)
				}
			}
		})
	}
}

// A percent literal never becomes an Int or a Byte, even when its value is
// whole. Where one is expected, or beside one, the error's help names the
// literal, says a percent is a Decimal or a Float and names the conversion.
func TestPercentLiteralIsNeverAnIntOrAByte(t *testing.T) {
	intHint := func(lit string) string {
		return "`" + lit + "` is a percent, which is a Decimal or a Float and never an Int: convert the Int value with `Int.to_decimal` or `Int.to_float`"
	}
	byteHint := func(lit string) string {
		return "`" + lit + "` is a percent, which is a Decimal or a Float and never a Byte: convert the Byte value with `Byte.to_int` and then `Int.to_decimal` or `Int.to_float`"
	}
	cases := []struct{ name, src, want, hint string }{
		{"Int binding", "fn f() -> Int\n  x: Int = 200%\n  x\nend\n",
			"type mismatch: expected Int, got Decimal", intHint("200%")},
		{"Int argument", "fn take(n: Int) -> Int\n  n\nend\n\nfn f() -> Int\n  take(50%)\nend\n",
			"argument 1: expected Int, got Decimal", intHint("50%")},
		{"Int result", "fn f() -> Int\n  100%\nend\n",
			"return type mismatch: expected Int, got Decimal", intHint("100%")},
		{"Int subtype", "fn f() -> PositiveInt\n  p: PositiveInt = 200%\n  p\nend\n",
			"expected PositiveInt, got Decimal", intHint("200%")},
		{"literal arithmetic where an Int is expected", "fn f() -> Int\n  x: Int = 2 * 50%\n  x\nend\n",
			"type mismatch: expected Int, got Decimal", intHint("50%")},
		{"beside an Int value, right", "fn f(n: Int) -> Int\n  n * 50%\nend\n",
			"`*` needs two values of one type, and these are Int and Decimal", intHint("50%")},
		{"beside an Int value, left", "fn f(n: Int) -> Int\n  -50% * n\nend\n",
			"`*` needs two values of one type, and these are Decimal and Int", intHint("50%")},
		{"Byte binding", "fn f() -> Byte\n  b: Byte = 50%\n  b\nend\n",
			"type mismatch: expected Byte, got Decimal", byteHint("50%")},
		{"beside a Byte value", "fn f(b: Byte) -> Byte\n  b * 50%\nend\n",
			"`*` needs two values of one type, and these are Byte and Decimal", byteHint("50%")},
		{"Int pattern", "fn f(n: Int) -> Int\n  case n\n    100% -> 1\n    _ -> 2\n  end\nend\n",
			"pattern 100% is a Decimal, but the value is an Int", intHint("100%")},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(c.src)
			expectStdlibError(t, errs, c.want)
			for _, e := range errs {
				if strings.Contains(e.Message, c.want) {
					for _, h := range e.Hints {
						if h == c.hint {
							return
						}
					}
					t.Fatalf("the error's help is %q, want %q", e.Hints, c.hint)
				}
			}
		})
	}
}

// A hover on a percent literal names its type and gives its value: the
// Decimal of its text, or the Float nearest it.
func TestPercentLiteralHoverGivesItsValue(t *testing.T) {
	fa, errs := checkSourceWithStdlib("fn f() -> (Decimal, Float, Float)\n  (250%, 10%, 200%)\nend\n")
	expectNoStdlibErrors(t, errs)
	want := map[string]struct {
		ty  analysis.Type
		doc string
	}{
		"250%": {analysis.TypeDecimal, "`250%` is `2.50d`."},
		"10%":  {analysis.TypeFloat, "`10%` is `0.1`."},
		"200%": {analysis.TypeFloat, "`200%` is `2.0`."},
	}
	for _, sym := range fa.References {
		w, ok := want[sym.Name]
		if !ok || sym.Kind != analysis.SymbolLiteral {
			continue
		}
		if sym.Type != w.ty || sym.Doc != w.doc {
			t.Errorf("the hover on `%s` is %v, %q; want %v, %q", sym.Name, sym.Type, sym.Doc, w.ty, w.doc)
		}
		delete(want, sym.Name)
	}
	for text := range want {
		t.Errorf("no hover on `%s`", text)
	}
}

// A percent literal and a literal of the same value are one key, as the
// value they make.
func TestPercentLiteralRepeatedKey(t *testing.T) {
	_, errs := checkSourceWithStdlib("fn f() -> Map<Decimal, Int>\n  {0.5d => 1, 50% => 2}\nend\n")
	expectStdlibError(t, errs, "key `50%` is given twice in this map literal")
}
