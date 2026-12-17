package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// expectLiteralTypes checks every Int literal the checker typed: one written
// in hex (`0x81`) is in a Byte position and must be a Byte, and every other
// one must be an Int.
func expectLiteralTypes(t *testing.T, fa *analysis.FileAnalysis) {
	t.Helper()
	seen := 0
	for node, ty := range fa.ExprTypes {
		lit, ok := node.(*ast.IntLit)
		if !ok || lit.Lexeme == "" {
			continue
		}
		seen++
		want := analysis.TypeInt
		if strings.HasPrefix(lit.Lexeme, "0x") {
			want = analysis.TypeByte
		}
		if analysis.ResolveTypeVar(ty) != want {
			t.Errorf("line %d: `%s` is %v, want %v", lit.Line, lit.Lexeme, ty, want)
		}
	}
	if seen == 0 {
		t.Fatal("no Int literal was typed")
	}
}

// An Int literal where a Byte is expected is a Byte, in each position that
// expects one.
func TestByteLiteralTakesItsTypeFromItsPosition(t *testing.T) {
	cases := []struct{ name, src string }{
		{"binding", "fn f() -> Byte\n  b: Byte = 0x81\n  b\nend\n"},
		{"list element", "fn f() -> List<Byte>\n  bytes: List<Byte> = [0x81, 0x00, 0x7F]\n  bytes\nend\n"},
		{"argument", "fn take(b: Byte) -> Byte\n  b\nend\n\nfn f() -> Byte\n  take(0x81)\nend\n"},
		{"list argument", "fn f() -> Bytes\n  Bytes.from_list([0x68, 0x69])\nend\n"},
		{"struct field", "struct Packet\n  tag: Byte\n  size: Int\nend\n\nfn f() -> Packet\n  Packet{tag: 0x07, size: 300}\nend\n"},
		{"tail", "fn f() -> Byte\n  0xFF\nend\n"},
		{"return", "fn f(early: Bool) -> Byte\n  if early then return 0x01\n  0x02\nend\n"},
		{"default", "fn f(b: Byte = 0x20) -> Byte\n  b\nend\n"},
		{"once", "once start: Byte = 0x02\n\nfn f() -> Byte\n  start\nend\n"},
		{"case pattern", "fn f(b: Byte) -> Int\n  case b\n    0x00 -> 1\n    0x7F -> 2\n    _ -> 3\n  end\nend\n"},
		{"payload pattern", "fn f(m: Option<Byte>) -> Int\n  case m\n    Some(0x81) -> 1\n    _ -> 2\n  end\nend\n"},
		{"equality right", "fn f?(b: Byte) -> Bool\n  b == 0x80\nend\n"},
		{"equality left", "fn f?(b: Byte) -> Bool\n  0x80 != b\nend\n"},
		{"list equality", "fn f?(bytes: List<Byte>) -> Bool\n  bytes == [0x81, 0x00]\nend\n"},
		{"bitwise right", "fn f(b: Byte) -> Byte\n  b &&& 0x7F\nend\n"},
		{"bitwise left", "fn f(b: Byte) -> Byte\n  0x80 ||| b ^^^ 0x0F\nend\n"},
		{"masked comparison", "fn f?(b: Byte) -> Bool\n  b &&& 0x80 == 0x00\nend\n"},
		{"generic constructor", "fn f() -> Option<Byte>\n  Some(0x81)\nend\n"},
		{"lambda", "fn f(bytes: List<Byte>) -> List<Byte>\n  bytes |> Iter.map(fn b -> b &&& 0x7F) |> Iter.to_list()\nend\n"},
		{"later list element", "fn f(b: Byte) -> List<Byte>\n  [b, 0x42]\nend\n"},
		{"later branch", "fn f(b: Byte, keep: Bool) -> Byte\n  x = if keep then b else 0x00\n  x\nend\n"},
		{"Int stays Int", "fn f() -> Int\n  n = 129\n  n + 1\nend\n"},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			fa, errs := checkSourceWithStdlib(c.src)
			expectNoStdlibErrors(t, errs)
			expectLiteralTypes(t, fa)
		})
	}
}

// Hex, binary, octal and underscored literals all fit when their value does.
func TestByteLiteralSpellings(t *testing.T) {
	_, errs := checkSourceWithStdlib("fn f() -> List<Byte>\n  [0xFF, 0b1000_0001, 0o377, 2_55, 0]\nend\n")
	expectNoStdlibErrors(t, errs)
}

// A literal outside 0 to 255 in a Byte position is an error that names the
// range, whatever its spelling and position.
func TestByteLiteralOutsideItsRange(t *testing.T) {
	cases := []struct{ name, src, want string }{
		{"decimal", "fn f() -> Byte\n  300\nend\n", "`300` does not fit in a Byte (0 to 255)"},
		{"hex", "fn f() -> List<Byte>\n  [0x100]\nend\n", "`0x100` does not fit in a Byte (0 to 255)"},
		{"binary", "fn f() -> Byte\n  0b1_0000_0000\nend\n", "`0b1_0000_0000` does not fit in a Byte (0 to 255)"},
		{"past 64 bits", "fn f() -> Byte\n  99999999999999999999999\nend\n", "`99999999999999999999999` does not fit in a Byte (0 to 255)"},
		{"negative", "fn f() -> Byte\n  -1\nend\n", "`-1` does not fit in a Byte (0 to 255)"},
		{"negative zero", "fn f() -> Byte\n  -0\nend\n", "a Byte literal has no sign: write `0` for `-0`"},
		{"pattern", "fn f(b: Byte) -> Int\n  case b\n    256 -> 1\n    _ -> 2\n  end\nend\n", "`256` does not fit in a Byte (0 to 255)"},
		{"negative pattern", "fn f(b: Byte) -> Int\n  case b\n    -2 -> 1\n    _ -> 2\n  end\nend\n", "`-2` does not fit in a Byte (0 to 255)"},
		{"comparison", "fn f?(b: Byte) -> Bool\n  b == 0x1FF\nend\n", "`0x1FF` does not fit in a Byte (0 to 255)"},
		{"operand", "fn f(b: Byte) -> Byte\n  b ||| 512\nend\n", "`512` does not fit in a Byte (0 to 255)"},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(c.src)
			expectStdlibError(t, errs, c.want)
		})
	}
}

// Only a literal takes Byte from its position: an Int value never converts.
func TestByteLiteralDoesNotConvertAnInt(t *testing.T) {
	_, errs := checkSourceWithStdlib("fn f() -> Byte\n  n = 0x81\n  b: Byte = n\n  b\nend\n")
	expectStdlibError(t, errs, "type mismatch: expected Byte, got Int")
}

// numberLiteralTypes is the type the checker recorded for each number
// literal in fa, by its spelling, at its subtype's base: every literal
// spelled one way must have one type.
func numberLiteralTypes(t *testing.T, fa *analysis.FileAnalysis) map[string]analysis.Type {
	t.Helper()
	out := map[string]analysis.Type{}
	for node, ty := range fa.ExprTypes {
		var text string
		switch lit := node.(type) {
		case *ast.IntLit:
			text = lit.Lexeme
		case *ast.FloatLit:
			text = lit.Lexeme
		case *ast.DecimalLit:
			text = lit.Lexeme
		case *ast.PercentLit:
			text = lit.Lexeme
		default:
			continue
		}
		if text == "" {
			continue
		}
		base := analysis.SubtypeBase(analysis.ResolveTypeVar(ty))
		if prev, seen := out[text]; seen && prev != base {
			t.Fatalf("`%s` is typed both %v and %v", text, prev, base)
		}
		out[text] = base
	}
	return out
}

// A number literal takes Float or Decimal where one is expected, in each
// position the Byte rule names, and from the other operand of an operator
// on either side. Literals with nothing expected keep their own types.
func TestNumberLiteralTakesItsTypeFromItsPosition(t *testing.T) {
	F, D, I := analysis.TypeFloat, analysis.TypeDecimal, analysis.TypeInt
	cases := []struct {
		name, src string
		want      map[string]analysis.Type
	}{
		{"binding", "fn f() -> Float\n  x: Float = 2\n  x\nend\n", map[string]analysis.Type{"2": F}},
		{"float as decimal", "fn f() -> Decimal\n  x: Decimal = 1.50\n  x\nend\n", map[string]analysis.Type{"1.50": D}},
		{"once", "once rate: Decimal = 4\n\nfn f() -> Decimal\n  rate\nend\n", map[string]analysis.Type{"4": D}},
		{"argument", "fn take(x: Float) -> Float\n  x\nend\n\nfn f() -> Float\n  take(3)\nend\n", map[string]analysis.Type{"3": F}},
		{"default", "fn f(x: Decimal = 0.25) -> Decimal\n  x\nend\n", map[string]analysis.Type{"0.25": D}},
		{"struct field", "struct P\n  x: Float\n  d: Decimal\nend\n\nfn f() -> P\n  P{x: 1, d: 2.5}\nend\n", map[string]analysis.Type{"1": F, "2.5": D}},
		{"result", "fn f() -> Decimal\n  7\nend\n", map[string]analysis.Type{"7": D}},
		{"list element", "fn f() -> List<Decimal>\n  [1, 2.5, 3d]\nend\n", map[string]analysis.Type{"1": D, "2.5": D, "3d": D}},
		{"tuple element", "fn f() -> (Float, Int)\n  (1, 2)\nend\n", map[string]analysis.Type{"1": F, "2": I}},
		{"generic constructor", "fn f() -> Option<Float>\n  Some(1)\nend\n", map[string]analysis.Type{"1": F}},
		{"explicit type argument", "fn same<T>(a: T) -> T\n  a\nend\n\nfn f() -> Float\n  same<Float>(2)\nend\n", map[string]analysis.Type{"2": F}},
		{"branches", "fn f(c: Bool) -> Decimal\n  if c then 1 else 0.5\nend\n", map[string]analysis.Type{"1": D, "0.5": D}},
		{"case arms", "fn f(n: Int) -> Float\n  case n\n    0 -> 1\n    _ -> 2\n  end\nend\n", map[string]analysis.Type{"1": F, "2": F}},
		{"float pattern", "fn f(x: Float) -> Int\n  case x\n    0 -> 1\n    _ -> 2\n  end\nend\n", map[string]analysis.Type{"0": F}},
		{"decimal pattern", "fn f(d: Decimal) -> Int\n  case d\n    1.5 -> 1\n    _ -> 2\n  end\nend\n", map[string]analysis.Type{"1.5": D}},
		{"operand right", "fn f(n: Decimal) -> Decimal\n  n * 2\nend\n", map[string]analysis.Type{"2": D}},
		{"operand left", "fn f(n: Decimal) -> Decimal\n  2 * n\nend\n", map[string]analysis.Type{"2": D}},
		{"float operand", "fn f(n: Decimal) -> Decimal\n  n + 0.5\nend\n", map[string]analysis.Type{"0.5": D}},
		{"divisor subtype", "fn f(n: Decimal, x: Float) -> (Decimal, Float)\n  (n / 4, x / 2)\nend\n", map[string]analysis.Type{"4": D, "2": F}},
		{"equality", "fn f?(n: Decimal) -> Bool\n  n == 2\nend\n", map[string]analysis.Type{"2": D}},
		{"ordering right", "fn f?(x: Float) -> Bool\n  x > 0\nend\n", map[string]analysis.Type{"0": F}},
		{"ordering left", "fn f?(x: Float) -> Bool\n  0 < x\nend\n", map[string]analysis.Type{"0": F}},
		{"operator called by name", "fn f(n: Decimal) -> Decimal\n  Divide.divide(n, 4)\nend\n", map[string]analysis.Type{"4": D}},
		{"operator called by name, piped", "fn f(n: Decimal) -> Decimal\n  n |> Multiply.multiply(3)\nend\n", map[string]analysis.Type{"3": D}},
		{"operator's type argument", "fn f() -> Float\n  Add.add<Float>(1, 2)\nend\n", map[string]analysis.Type{"1": F, "2": F}},
		{"operator's type argument, partial", "fn f() -> Float\n  g = fn x: Float -> Add.add<Float>(x, 2)\n  g(1.0)\nend\n", map[string]analysis.Type{"2": F}},
		{"literal arithmetic", "fn f() -> Float\n  7 / 2\nend\n", map[string]analysis.Type{"7": F, "2": F}},
		{"nested arithmetic", "fn f() -> Decimal\n  -(1 + 2) / 4\nend\n", map[string]analysis.Type{"1": D, "2": D, "4": D}},
		{"generic call value first", "fn pick<T>(_a: T, b: T) -> T\n  b\nend\n\nfn f(n: Decimal) -> Decimal\n  pick(n, 2)\nend\n", map[string]analysis.Type{"2": D}},
		{"generic call literal first", "fn pick<T>(_a: T, b: T) -> T\n  b\nend\n\nfn f(n: Decimal) -> Decimal\n  pick(2, n)\nend\n", map[string]analysis.Type{"2": D}},
		{"generic call literal before a lambda", "fn run<S>(start: S, update: (S) -> S, view: (S) -> String) -> String\n  view(update(start))\nend\n\nfn grow(r: Float) -> Float\n  r\nend\n\nfn f() -> String\n  run(20, grow, fn r -> \"${r}\")\nend\n", map[string]analysis.Type{"20": F}},
		{"generic call literal types its lambda", "fn fold<A>(start: A, step: (A) -> A) -> A\n  step(start)\nend\n\nfn f() -> Int\n  fold(3, fn a -> a + 1)\nend\n", map[string]analysis.Type{"3": I, "1": I}},
		{"list of literals before a function", "fn half(x: Float) -> Float\n  x / 2\nend\n\nfn f() -> List<Float>\n  Iter.map([-120, 0], half) |> Iter.to_list()\nend\n", map[string]analysis.Type{"120": F, "0": F}},
		{"list of literals piped to a function", "fn half(x: Float) -> Float\n  x / 2\nend\n\nfn f() -> List<Float>\n  [-120, 0] |> Iter.map(half) |> Iter.to_list()\nend\n", map[string]analysis.Type{"120": F, "0": F}},
		{"list of literals piped to a lambda", "fn f() -> List<Int>\n  [1, 3] |> Iter.map(fn n -> n * 2) |> Iter.to_list()\nend\n", map[string]analysis.Type{"1": I, "3": I, "2": I}},
		{"later element", "fn f(x: Float) -> List<Float>\n  [x, 2]\nend\n", map[string]analysis.Type{"2": F}},
		{"later branch", "fn f(x: Float) -> Float\n  y = if x > 1 then x else 0\n  y\nend\n", map[string]analysis.Type{"1": F, "0": F}},
		{"float subtype", "fn f() -> PositiveFloat\n  p: PositiveFloat = 2\n  p\nend\n", map[string]analysis.Type{"2": F}},
		{"decimal subtype", "fn f() -> NonZeroDecimal\n  q: NonZeroDecimal = 0.5\n  q\nend\n", map[string]analysis.Type{"0.5": D}},
		{"beside a decimal literal", "fn f?() -> Bool\n  q = 1d / 3\n  s = 1 + 1.50d\n  t = 0.5 + 1d\n  q == s and s == t\nend\n", map[string]analysis.Type{"3": D, "1": D, "0.5": D}},
		{"beside a float literal", "fn f?() -> Bool\n  x = 1 + 2.5\n  2 == 1.0 and x > 3.0\nend\n", map[string]analysis.Type{"1": F, "2": F}},
		{"nested beside a decimal literal", "fn f?() -> Bool\n  y = -(1 + 2) * 1.5d\n  y < 0d\nend\n", map[string]analysis.Type{"1": D, "2": D}},
		{"beside a type whose operator takes it", "import std::money.Money\n\nfn f(m: Money) -> List<Money>\n  [m * 0.5, m * (1 + 1.5), Multiply.multiply(m, 0.75), m |> Multiply.multiply(0.125)]\nend\n",
			map[string]analysis.Type{"0.5": D, "1": D, "1.5": D, "0.75": D, "0.125": D}},
		{"on the left of a type with an impl for the literal's type", "struct Box\n  n: Decimal\nend\n\nimpl Multiply<Box, Box> for Decimal\n  fn multiply(d: Decimal, rhs: Box) -> Box\n    Box{n: d * rhs.n}\n  end\nend\n\nfn f(b: Box) -> Box\n  0.25 * b\nend\n",
			map[string]analysis.Type{"0.25": D}},
		{"beside a type whose operator takes its own type", "import std::money.Money\n\nfn f(m: Money) -> List<Money>\n  [m * 2, m * 15%]\nend\n",
			map[string]analysis.Type{"2": I, "15%": D}},
		{"nothing expected", "fn f() -> (Int, Float, Decimal, Int)\n  a = 2\n  b = 2.5\n  c = 2d\n  d = 7 / 3\n  (a, b, c, d)\nend\n", map[string]analysis.Type{"2": I, "2.5": F, "2d": D, "7": I, "3": I}},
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

// A literal is held to the type its position gives it, and only a literal
// takes a type from its position. Each refusal names the literal or the
// operands, and the help says what to write instead.
func TestNumberLiteralRefusals(t *testing.T) {
	cases := []struct{ name, src, want, hint string }{
		{"exponent where a Decimal is expected", "fn f() -> Decimal\n  1e3\nend\n",
			"`1e3` is not a Decimal: an exponent is not allowed in a Decimal", ""},
		{"whole number no Float holds", "fn f() -> Float\n  9007199254740993\nend\n",
			"`9007199254740993` is not a Float: a Float holds every whole number up to 2^53 and only some past it, and not this one", ""},
		{"decimal literal where a Float is expected", "fn take(x: Float) -> Float\n  x\nend\n\nfn f() -> Float\n  take(2.5d)\nend\n",
			"argument 1: expected Float, got Decimal", "a literal with a `d` is always a Decimal: write `2.5` for a Float"},
		{"a binding does not convert", "fn f(n: Decimal) -> Decimal\n  x = 2\n  n * x\nend\n",
			"`*` needs two values of one type, and these are Decimal and Int",
			"only a literal takes the other operand's type: annotate the binding of `x` (`x: Decimal = ...`) so the literal it holds is a Decimal, or convert it with `Int.to_decimal`"},
		{"a Float binding does not convert", "fn f(n: Decimal) -> Decimal\n  y = 2.5\n  n + y\nend\n",
			"`+` needs two values of one type, and these are Decimal and Float",
			"only a literal takes the other operand's type: annotate the binding of `y` (`y: Decimal = ...`) so the literal it holds is a Decimal, or convert it with `Float.to_decimal`"},
		{"an exponent beside a decimal literal", "fn f?() -> Bool\n  _ = 1e3 + 1d\n  True\nend\n",
			"`1e3` is not a Decimal: an exponent is not allowed in a Decimal", ""},
		{"a Float binding beside a Money", "import std::money.Money\n\nfn f(m: Money) -> Money\n  rate = 0.5\n  m * rate\nend\n",
			"no matching Multiply impl for Money * Float", ""},
		{"a float literal no impl takes", "import std::duration.Duration\n\nfn f(d: Duration) -> Duration\n  d * 2.5\nend\n",
			"binary * right operand mismatch: Multiply expects Int, got Float", ""},
		{"a count on the left of a Duration", "import std::duration.Duration\n\nfn f(d: Duration) -> Duration\n  2 * d\nend\n",
			"`*` needs two values of one type, and these are Int and Duration",
			"`*` is defined with the Duration on the left, `Duration * Int`: swap the operands"},
		{"a rate on the left of a Money", "import std::money.Money\n\nfn f(m: Money) -> Money\n  15% * m\nend\n",
			"`*` needs two values of one type, and these are Decimal and Money",
			"`*` is defined with the Money on the left, `Money * Decimal`: swap the operands"},
		{"a float literal on the left of a Money", "import std::money.Money\n\nfn f(m: Money) -> Money\n  0.5 * m\nend\n",
			"`*` needs two values of one type, and these are Float and Money",
			"`*` is defined with the Money on the left, `Money * Decimal`: swap the operands"},
		{"a Duration on the left of an Instant", "import\n  std::duration.Duration\n  std::instant.Instant\nend\n\nfn f(d: Duration, at: Instant) -> Instant\n  d + at\nend\n",
			"binary + right operand mismatch: Add expects Duration, got Instant",
			"`+` is defined with the Instant on the left, `Instant + Duration`: swap the operands"},
		{"a binding compared with a literal", "fn f?() -> Bool\n  i = 1\n  i == 1.0\nend\n",
			"equality type mismatch: Int vs Float", ""},
		{"a decimal literal divisor of zero", "fn f?() -> Bool\n  _ = 1d / 0\n  True\nend\n",
			"division by zero: the divisor is the literal 0", ""},
		{"a literal Decimal divisor of zero", "fn f(n: Decimal) -> Decimal\n  n / 0\nend\n",
			"division by zero: the divisor is the literal 0", ""},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(c.src)
			expectStdlibError(t, errs, c.want)
			if c.hint == "" {
				return
			}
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

// A hover on a literal that took its type from its position names the type.
func TestNumberLiteralHoverNamesItsType(t *testing.T) {
	fa, errs := checkSourceWithStdlib("fn f() -> (Float, Decimal)\n  (2, 1.50)\nend\n")
	expectNoStdlibErrors(t, errs)
	want := map[string]analysis.Type{"2": analysis.TypeFloat, "1.50": analysis.TypeDecimal}
	for _, sym := range fa.References {
		if sym.Kind != analysis.SymbolLiteral {
			continue
		}
		if w, ok := want[sym.Name]; ok {
			if sym.Type != w {
				t.Errorf("the hover on `%s` names %v, want %v", sym.Name, sym.Type, w)
			}
			delete(want, sym.Name)
		}
	}
	for text := range want {
		t.Errorf("no hover on `%s`", text)
	}
}
