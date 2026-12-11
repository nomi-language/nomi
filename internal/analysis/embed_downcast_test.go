package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// An embedded type widens into its enum: a Circle is a Shape wherever a
// Shape is expected. The enum never narrows into an embedded type at a
// position: a Shape may hold another variant, so the only way to get a
// Circle from a Shape is a match, including the narrowing of a matched name.
// Every position below once accepted the Shape, and the IR builder then
// declined the program, so the front end accepted a program that could not
// run.
const embedDowncastDecls = `struct Circle
  radius: Float
end

type Id Int end

enum Shape
  embeds Circle
  Point
end

enum Who
  embeds Id
  Nobody
end

struct Holder
  c: Circle
end

interface Area
  fn area(a: self) -> Float
end

impl Area for Circle
  fn area(c: Circle) -> Float
    c.radius
  end
end

fn take(c: Circle) -> Float
  c.radius
end

fn take_named(c: Circle, n: Int) -> Float
  c.radius + Int.to_float(n)
end

fn take_id(i: Id) -> Id
  i
end

fn takes(cs: List<Circle>) -> Int
  Iter.count(cs)
end

fn wants?(s: Shape) -> Bool
  s == Shape.Point
end

fn two<T>(a: T, b: T) -> T
  if a == b then a else b
end

`

const downcastHint = "\nhelp: Shape may hold a variant other than Circle, and only a match narrows it: `case value` with the arm `.Circle{..} -> ...`"

// expectExactDiag fails unless one error reads exactly want, message and
// hints.
func expectExactDiag(t *testing.T, errs []analysis.TypeError, want string) {
	t.Helper()
	msgs := make([]string, len(errs))
	for i, e := range errs {
		if diagText(e) == want {
			return
		}
		msgs[i] = diagText(e)
	}
	t.Fatalf("expected the error\n  %s\ngot %d errors:\n  %s", want, len(errs), strings.Join(msgs, "\n  "))
}

func TestEmbedDowncast_EveryPositionRefusesTheEnum(t *testing.T) {
	for _, tc := range []struct {
		name, decls, body, want string
	}{
		{"an argument", "", "  _ = take(s)\n",
			"argument 1: expected Circle, got Shape" + downcastHint},
		{"a named argument", "", "  _ = take_named(n: 1, c: s)\n",
			"argument 'c': expected Circle, got Shape" + downcastHint},
		{"a pipe argument", "", "  _ = s |> take()\n",
			"`take` takes a Circle as its first argument, but the pipe passes a Shape" + downcastHint},
		{"an interface function's self", "", "  _ = Circle.area(s)\n",
			"argument 1: expected Circle, got Shape" + downcastHint},
		{"a lambda's parameter", "", "  f = fn c: Circle -> c.radius\n  _ = f(s)\n",
			"argument 1: expected Circle, got Shape" + downcastHint},
		{"an annotated binding", "", "  c: Circle = s\n  _ = c\n",
			"type mismatch: expected Circle, got Shape" + downcastHint},
		{"a struct field", "", "  h = Holder{c: s}\n  _ = h\n",
			"field 'c' of Holder: expected Circle, got Shape" + downcastHint},
		{"a list element", "", "  cs: List<Circle> = [s]\n  _ = cs\n",
			"list element type mismatch: expected Circle, got Shape" + downcastHint},
		{"a map value", "", "  m: Map<Int, Circle> = {1 => s}\n  _ = m\n",
			"map value type mismatch: expected Circle, got Shape" + downcastHint},
		{"a set element", "", "  xs: Set<Circle> = Set[s]\n  _ = xs\n",
			"set element type mismatch: expected Circle, got Shape" + downcastHint},
		{"a tuple element", "", "  p: (Circle, Int) = (s, 1)\n  _ = p\n",
			"type mismatch: expected (Circle, Int), got (Shape, Int)" + downcastHint},
		{"a record field", "", "  r: {c: Circle} = {c: s}\n  _ = r\n",
			"type mismatch: expected {c: Circle}, got {c: Shape}" + downcastHint},
		{"a type argument", "", "  m: Option<Circle> = Some(s)\n  _ = m\n",
			"type mismatch: expected Option<Circle>, got Option<Shape>" + downcastHint},
		{"a list argument", "", "  ss: List<Shape> = [s]\n  _ = takes(ss)\n",
			"argument 1: expected List<Circle>, got List<Shape>" + downcastHint},
		{"a function's result", "", "  f: () -> Circle = fn -> s\n  _ = f\n",
			"type mismatch: expected () -> Circle, got () -> Shape" + downcastHint},
		{"a generic call's result", "", "  x: Circle = two(Circle{radius: 1.0}, s)\n  _ = x\n",
			"type mismatch: expected Circle, got Shape" + downcastHint},
		{"a generic call's result as an argument", "", "  _ = take(two(Circle{radius: 1.0}, s))\n",
			"argument 1: expected Circle, got Shape" + downcastHint},
		{"an if join", "", "  x = if wants?(s) then Circle{radius: 1.0} else s\n  _ = take(x)\n",
			"argument 1: expected Circle, got Shape" + downcastHint},
		{"a case join", "", "  x = case s\n    .Point -> Circle{radius: 1.0}\n    _ -> s\n  end\n  _ = take(x)\n",
			"argument 1: expected Circle, got Shape" + downcastHint},
		{"a nested list join", "", "  xs = [(1, Circle{radius: 1.0}), (2, s)]\n  ys: List<(Int, Circle)> = xs\n  _ = ys\n",
			"type mismatch: expected List<(Int, Circle)>, got List<(Int, Shape)>" + downcastHint},
		{"a list of lists join", "", "  xs = [[Circle{radius: 1.0}], [s]]\n  ys: List<List<Circle>> = xs\n  _ = ys\n",
			"type mismatch: expected List<List<Circle>>, got List<List<Shape>>" + downcastHint},
		{"a map key join", "", "  m = {Circle{radius: 1.0} => 1, s => 2}\n  n: Map<Circle, Int> = m\n  _ = n\n",
			"type mismatch: expected Map<Circle, Int>, got Map<Shape, Int>" + downcastHint},
		{"a nested if join", "", "  x = if wants?(s) then (1, Circle{radius: 1.0}) else (2, s)\n  _ = take(x.second)\n",
			"argument 1: expected Circle, got Shape" + downcastHint},
		{"elements no side of which takes the other", "", "  _ = [(Circle{radius: 1.0}, s), (s, Circle{radius: 1.0})]\n",
			"list element type mismatch: expected (Circle, Shape), got (Shape, Circle)" + downcastHint},
		{"a binding's fallback", "", "  m: Option<Circle> = None\n  Some(c) = m else\n      s\n  end\n  _ = c\n",
			"the fallback stands in for Some's payload of type Circle, got Shape" + downcastHint},
		{"a Struct.update patch", "", "  h = Holder{c: Circle{radius: 1.0}}\n  _ = Struct.update(h, {c: s})\n",
			"field 'c' of Holder: expected Circle, got Shape" + downcastHint},
		{"an embedded distinct", "", "  w = Who.Nobody\n  _ = take_id(w)\n",
			"argument 1: expected Id, got Who\nhelp: Who may hold a variant other than Id, and only a match narrows it: `case value` with the arm `.Id(_) -> ...`"},
		{"a parameter default", "fn d(c: Circle = Shape.Point) -> Float\n  c.radius\nend\n\n", "  _ = d()\n",
			"default value for parameter 'c' is Shape, expected Circle"},
		{"a field default", "struct H\n  c: Circle = Shape.Point\nend\n\n", "  _ = H{}\n",
			"field 'c' of H: expected Circle, got Shape" + downcastHint},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := embedDowncastDecls + tc.decls + "fn main()\n  s = Shape.Point\n" + tc.body + "end\n"
			_, errs := checkSourceWithStdlib(src)
			expectExactDiag(t, errs, tc.want)
		})
	}
}

// A function's result and a try's error flow into a declared type, and an
// impl function's signature into its interface's.
func TestEmbedDowncast_DeclarationsRefuseTheEnum(t *testing.T) {
	for _, tc := range []struct {
		name, src, want string
	}{
		{"a function's tail", "fn get(s: Shape) -> Circle\n  s\nend\n",
			"return type mismatch: expected Circle, got Shape" + downcastHint},
		{"a return", "fn get(s: Shape) -> Circle\n  if wants?(s) then\n    return s\n  end\n  Circle{radius: 1.0}\nend\n",
			"return type mismatch: expected Circle, got Shape" + downcastHint},
		{"a result's payload", "fn get(s: Shape) -> Result<Circle, String>\n  Ok(s)\nend\n",
			"return type mismatch: expected Result<Circle, String>, got Result<Shape, _>" + downcastHint},
		{"a try's error", "fn inner() -> Result<Int, Shape>\n  Err(Shape.Point)\nend\n\nfn outer() -> Result<Int, Circle>\n  n = try inner()\n  Ok(n)\nend\n",
			"`try` error type mismatch: expected Circle, got Shape (the enclosing function returns Result<Int, Circle>); convert the error before the `try`, for example with Result.map_err" + downcastHint},
		{"an impl parameter", "interface Edge\n  fn edge(a: self, other: Shape) -> Float\nend\n\nimpl Edge for Circle\n  fn edge(c: Circle, other: Circle) -> Float\n    c.radius + other.radius\n  end\nend\n",
			"impl function 'edge': parameter 2 has type Circle, but interface 'Edge' declares Shape, and Shape may hold a variant other than Circle\nhelp: interface 'Edge' requires `fn edge(a: Circle, other: Shape) -> Float`"},
		{"an impl result", "interface Make\n  fn make(a: self) -> Circle\nend\n\nimpl Make for Circle\n  fn make(c: Circle) -> Shape\n    c\n  end\nend\n",
			"impl function 'make': return type Shape does not match interface 'Make' return type Circle, and Shape may hold a variant other than Circle\nhelp: interface 'Make' requires `fn make(a: Circle) -> Circle`"},
		{"an impl's self", "interface Size\n  fn size(a: self) -> Float\nend\n\nimpl Size for Circle\n  fn size(c: Shape) -> Float\n    if wants?(c) then 1.0 else 2.0\n  end\nend\n",
			"impl function 'size': parameter 1 has type Shape, but it stands for `self`, which this block implements for Circle\nhelp: interface 'Size' requires `fn size(a: Circle) -> Float`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSourceWithStdlib(embedDowncastDecls + tc.src)
			expectExactDiag(t, errs, tc.want)
		})
	}
}

// The mirror: a Circle still enters every Shape position, a join of a Circle
// and a Shape is a Shape, `==` compares a Circle with a Shape as two Shapes,
// and a name matched against `.Circle{..}` is a Circle in its arm.
func TestEmbedDowncast_WideningAndNarrowingAreAccepted(t *testing.T) {
	for _, tc := range []struct{ name, body string }{
		{"an argument", "  _ = wants?(c)\n"},
		{"an annotated binding", "  x: Shape = c\n  _ = x\n"},
		{"a list element", "  xs: List<Shape> = [c, Shape.Point]\n  _ = xs\n"},
		{"a list argument", "  _ = Iter.count([c, s])\n"},
		{"a type argument", "  m: Option<Shape> = Some(c)\n  _ = m\n"},
		{"an if join", "  x = if wants?(s) then c else s\n  _ = wants?(x)\n"},
		{"a case join", "  x = case s\n    .Point -> c\n    _ -> s\n  end\n  _ = wants?(x)\n"},
		{"a map join", "  m = {1 => c, 2 => s}\n  ss: Map<Int, Shape> = m\n  _ = ss\n"},
		{"a nested list join", "  xs = [(1, c), (2, s)]\n  ys: List<(Int, Shape)> = xs\n  _ = ys\n"},
		{"a nested vector join", "  xs = Vector[[c], [s]]\n  ys: Vector<List<Shape>> = xs\n  _ = ys\n"},
		{"a nested map join", "  m = {1 => (1, s), 2 => (2, c)}\n  n: Map<Int, (Int, Shape)> = m\n  _ = n\n"},
		{"a generic call", "  _ = wants?(two(c, s))\n  _ = wants?(two(s, c))\n"},
		{"equality", "  _ = c == s\n  _ = s == c\n"},
		{"a narrowed arm", "  _ = case s\n    .Circle{radius: _} -> take(s)\n    .Point -> 0.0\n  end\n"},
		{"a narrowed if", "  _ = if .Circle{radius: _} = s then\n    take(s)\n  else\n    0.0\n  end\n"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := embedDowncastDecls + "fn main()\n  s = Shape.Point\n  c = Circle{radius: 1.0}\n" + tc.body + "end\n"
			_, errs := checkSourceWithStdlib(src)
			expectNoStdlibErrors(t, errs)
		})
	}
	_, errs := checkSourceWithStdlib(embedDowncastDecls + "fn back(c: Circle) -> Shape\n  c\nend\n\nfn back_return(c: Circle) -> Shape\n  return c\nend\n")
	expectNoStdlibErrors(t, errs)
}

// The arm a downcast's hint names is one the checker accepts: written into
// a match of the enum, it checks. The hint for an embedded struct named
// `.Circle{}`, which leaves out the struct's fields, and the checker refused
// it.
func TestEmbedDowncast_TheHintsArmChecks(t *testing.T) {
	for _, tc := range []struct{ name, refused, subject string }{
		{"an embedded struct", "  _ = take(s)\n", "s"},
		{"an embedded distinct", "  _ = take_id(w)\n", "w"},
		{"a callback", "  _ = Iter.map([s], take) |> Iter.count()\n", "s"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			head := embedDowncastDecls + "fn main()\n  s = Shape.Point\n  w = Who.Nobody\n"
			_, errs := checkSourceWithStdlib(head + tc.refused + "end\n")
			arm := ""
			for _, e := range errs {
				for _, h := range e.Hints {
					if _, after, ok := strings.Cut(h, "the arm `"); ok {
						arm, _, _ = strings.Cut(after, " -> ")
					}
				}
			}
			if arm == "" {
				t.Fatalf("no error's hint names an arm: %v", errs)
			}
			_, errs = checkSourceWithStdlib(head + "  _ = case " + tc.subject + "\n    " + arm + " -> 1\n    _ -> 0\n  end\nend\n")
			expectNoStdlibErrors(t, errs)
		})
	}
}

// A function value passed to a generic callee takes the values the callee
// gives it, so a function over an embedded type does not fit where a
// function over the enum is expected: `take` would be called with a Shape
// that may be a Point. The unification failed on that parameter, nothing
// was reported, and the error the program got was "the type argument U of
// `Iter.map` is not determined".
func TestEmbedDowncast_AFunctionOverTheEmbeddedTypeIsRefusedAsACallback(t *testing.T) {
	takeHint := "\nhelp: pass a function that takes a Shape and matches it first, with `case value` and the arm `.Circle{..} -> take(value) ...`"
	for _, tc := range []struct {
		name, body, want string
	}{
		{"Iter.map", "  _ = Iter.map(ss, take) |> Iter.count()\n",
			"argument 2: `take` takes a Circle, but `Iter.map` calls it with a Shape, and a Shape may hold a variant other than Circle" + takeHint},
		{"a binding of the result", "  xs = Iter.map(ss, take) |> Iter.to_list()\n  _ = xs\n",
			"argument 2: `take` takes a Circle, but `Iter.map` calls it with a Shape, and a Shape may hold a variant other than Circle" + takeHint},
		{"a pipe stage", "  _ = ss |> Iter.map(take) |> Iter.count()\n",
			"argument 2: `take` takes a Circle, but `Iter.map` calls it with a Shape, and a Shape may hold a variant other than Circle" + takeHint},
		{"Option.map", "  _ = Option.map(Some(s), take)\n",
			"argument 2: `take` takes a Circle, but `Option.map` calls it with a Shape, and a Shape may hold a variant other than Circle" + takeHint},
		{"a lambda", "  _ = Iter.map(ss, fn c: Circle -> c.radius) |> Iter.count()\n",
			"argument 2: the lambda takes a Circle, but `Iter.map` calls it with a Shape, and a Shape may hold a variant other than Circle\nhelp: pass a function that takes a Shape and matches it first, with `case value` and the arm `.Circle{..} -> ...`"},
		{"a nested parameter", "  nested: List<List<Shape>> = [[s]]\n  _ = Iter.map(nested, takes) |> Iter.count()\n",
			"argument 2: `takes` takes a List<Circle>, but `Iter.map` calls it with a List<Shape>, and a Shape may hold a variant other than Circle" + downcastHint},
		{"an embedded distinct", "  _ = Iter.map([Who.Nobody], take_id) |> Iter.count()\n",
			"argument 2: `take_id` takes an Id, but `Iter.map` calls it with a Who, and a Who may hold a variant other than Id\nhelp: pass a function that takes a Who and matches it first, with `case value` and the arm `.Id(_) -> take_id(value) ...`"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := embedDowncastDecls + "fn main()\n  s = Shape.Point\n  ss: List<Shape> = [s]\n  _ = ss\n" + tc.body + "end\n"
			_, errs := checkSourceWithStdlib(src)
			expectExactDiag(t, errs, tc.want)
			if len(errs) != 1 {
				t.Errorf("want only that error, got %d: %v", len(errs), errs)
			}
		})
	}
}

// The mirror: a function over the enum fits where a function over an
// embedded type is expected, since every Circle is a Shape.
func TestEmbedDowncast_AFunctionOverTheEnumIsAcceptedAsACallback(t *testing.T) {
	src := embedDowncastDecls + "fn main()\n  cs = [Circle{radius: 1.0}]\n  _ = Iter.map(cs, wants?) |> Iter.to_list()\n  _ = cs |> Iter.map(wants?) |> Iter.count()\n  _ = Option.map(Some(Circle{radius: 1.0}), wants?)\nend\n"
	_, errs := checkSourceWithStdlib(src)
	expectNoStdlibErrors(t, errs)
}

// A comparison operand checked against the other operand's type, because it
// needs an expected type (`Shape.Point` in a literal), keeps its own type
// when the other's is the narrower by `embeds`: `[c, c] == [s, Shape.Point]`
// compares a List<Circle> with a List<Shape> as `[c] == [s]` does. It once
// reported "list element type mismatch: expected Circle, got Shape" at each
// Shape item. Either order, for a list, a tuple, an Option and a map (key and
// value), and a bound name on the narrow side.
func TestEmbedDowncast_AComparisonOperandKeepsTheWiderType(t *testing.T) {
	for _, tc := range []struct{ name, body, wide string }{
		{"a list, narrow on the left", "  _ = [c, c] == [s, Shape.Point]\n", "List<Shape>"},
		{"a list, narrow on the right", "  _ = [s, Shape.Point] != [c, c]\n", "List<Shape>"},
		{"a bound list", "  cs = [c]\n  _ = cs == [Shape.Point]\n", "List<Shape>"},
		{"a tuple", "  _ = (c, Shape.Point) == (s, Shape.Point)\n", "(Shape, Shape)"},
		{"a tuple, narrow on the right", "  _ = (s, Shape.Point) == (c, Shape.Point)\n", "(Shape, Shape)"},
		{"an Option", "  m = Some(c)\n  _ = m == Some(Shape.Point)\n", "Option<Shape>"},
		{"an Option, narrow on the right", "  m = Some(c)\n  _ = Some(Shape.Point) != m\n", "Option<Shape>"},
		{"a map key and value", "  _ = {c => c} == {s => Shape.Point}\n", "Map<Shape, Shape>"},
		{"a map, narrow on the right", "  _ = {s => Shape.Point} == {c => c}\n", "Map<Shape, Shape>"},
		{"a list of Option", "  _ = [Some(c)] == [Some(s), Some(Shape.Point)]\n", "List<Option<Shape>>"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := embedDowncastDecls + "fn main()\n  s = Shape.Point\n  c = Circle{radius: 1.0}\n" + tc.body + "end\n"
			fa, errs := checkSourceWithStdlib(src)
			expectNoStdlibErrors(t, errs)
			for n, ty := range fa.ExprTypes {
				if _, isBinary := n.(*ast.Binary); !isBinary && ty != nil && ty.String() == tc.wide {
					return
				}
			}
			t.Fatalf("no operand is typed %s", tc.wide)
		})
	}
}

// The mirror: an operand that does not fit the other's type, and is not the
// wider of the two by `embeds`, keeps the error the check against the other
// type reports.
func TestEmbedDowncast_AComparisonOperandOfAnotherTypeStillFails(t *testing.T) {
	for _, tc := range []struct{ name, body, want string }{
		{"an element of another type", "  _ = [1] == [Shape.Point]\n",
			"list element type mismatch: expected Int, got Shape"},
		{"a mixed list", "  _ = [c] == [Shape.Point, 1]\n",
			"list element type mismatch: expected Circle, got Shape" + downcastHint},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := embedDowncastDecls + "fn main()\n  s = Shape.Point\n  c = Circle{radius: 1.0}\n" + tc.body + "  _ = s\nend\n"
			_, errs := checkSourceWithStdlib(src)
			expectExactDiag(t, errs, tc.want)
		})
	}
}
