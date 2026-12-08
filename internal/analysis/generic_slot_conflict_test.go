package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
)

// A generic call's argument that no solution of the parameter's type
// variables makes fit is an argument mismatch at the argument
// (reportGenericArgMismatch). The checker used to drop such a failed
// unification unless the parameter was an interface or a record, so
// `weight((10, "x"))` against `(Float, T)` checked and the IR builder then
// declined the call; the same argument to a parameter with no type parameter
// in it was rejected.

const genericSlotDecls = `struct Point
    x: Int
end

struct Size
    w: Int
end

fn weight<T>(pair: (Float, T)) -> Float
    pair.first
end

fn nested<T>(pair: ((Float, T), Int)) -> Float
    pair.first.first
end

fn rest<T>(pairs: List<(Float, T)>) -> Int
    _ = pairs
    0
end

fn weights<T>(pairs: List<(NonNegativeFloat, T)>) -> Int
    _ = pairs
    0
end

fn weight_vector<T>(pairs: Vector<(NonNegativeFloat, T)>) -> Int
    _ = pairs
    0
end

fn weight_set<T>(pairs: Set<(NonNegativeFloat, T)>) -> Int where T: Hashable
    _ = pairs
    0
end

fn weight_map<T>(pairs: Map<NonNegativeFloat, T>) -> Int
    _ = pairs
    0
end

fn floats<T>(xs: List<Float>, tag: T) -> T
    _ = xs
    tag
end

fn option<T>(m: Option<Float>, tag: T) -> T
    _ = m
    tag
end

fn result?<T>(r: Result<Float, T>) -> Bool
    Result.ok?(r)
end

fn record<T>(r: {w: Float, t: T}) -> Float
    r.w
end

fn first<T>(pair: (Point, T)) -> Point
    pair.first
end

fn label<T>(pair: (String, T)) -> String
    pair.first
end

fn walk<T>(xs: List<T>) -> Int
    Iter.each(xs, fn _x -> 5)
    Iter.count(xs)
end

`

// genericSlotSource puts stmt on a line of its own, at column 5.
func genericSlotSource(stmt string) (src string, line int) {
	imports := ""
	if strings.Contains(stmt, "Generator.") {
		imports = "import std::random.Generator\n\n"
	}
	head := imports + genericSlotDecls + "fn main()\n"
	return head + "    " + stmt + "\n    _ = x\nend\n", strings.Count(head, "\n") + 1
}

func TestGenericSlotConflict_MismatchIsRejectedAtTheArgument(t *testing.T) {
	for _, tc := range []struct {
		stmt string
		// arg is the text the error starts at.
		arg  string
		want string
	}{
		{`x = weight((True, "x"))`, `(True`, "argument 1: expected (Float, T), got (Bool, String)"},
		{`x = nested(((True, "x"), 1))`, `((True`, "argument 1: expected ((Float, T), Int), got ((Bool, String), Int)"},
		{`x = rest([(True, "x")])`, `[`, "argument 1: expected List<(Float, T)>, got List<(Bool, String)>"},
		{`x = weights([(1.0, "x"), (2.0, 1)])`, `(2.0`, "list element type mismatch: expected (NonNegativeFloat, String), got (NonNegativeFloat, Int)"},
		{`x = weight_vector([(1.0, "x"), (2.0, 1)])`, `(2.0`, "vector element type mismatch: expected (NonNegativeFloat, String), got (NonNegativeFloat, Int)"},
		{`x = weight_set(Set[(1.0, "x"), (2.0, 1)])`, `(2.0`, "set element type mismatch: expected (NonNegativeFloat, String), got (NonNegativeFloat, Int)"},
		{`x = weight_map({1.0 => "x", 2.0 => 1})`, `1}`, "map value type mismatch: expected String, got Int"},
		{`x = result?(Ok(True))`, `True`, "argument 1: expected Float, got Bool"},
		{`x = Generator.weighted([(True, "bad")])`, `True,`, "type mismatch: expected NonNegativeFloat, got Bool"},
		{`x = first((Size{w: 1}, "x"))`, `(Size`, "argument 1: expected (Point, T), got (Size, String)"},
		{`x = label((Point{x: 1}, 2))`, `(Point`, "argument 1: expected (String, T), got (Point, Int)"},
		{`x = first((1, "x"))`, `(1`, "argument 1: expected (Point, T), got (Int, String)"},
		{`x = weight((1.0, "x", 2))`, `(1.0`, "argument 1: expected (Float, T), got (Float, String, Int)"},
		{`x = record({w: True, t: 1})`, `{w`, "argument 1: expected {w: Float, t: T}, got {w: Bool, t: Int}"},
		{`x = option(Some(True), 1)`, `True`, "argument 1: expected Float, got Bool"},
		{`x = floats([True], 1)`, `True]`, "list element type mismatch: expected Float, got Bool"},
		{`x = Generator.weighted([(1.0, "ok"), (True, "x")])`, `True, "x"`, "type mismatch: expected NonNegativeFloat, got Bool"},
	} {
		src, line := genericSlotSource(tc.stmt)
		_, errs := checkSourceWithStdlib(src)
		expectStdlibError(t, errs, tc.want)
		col := 5 + strings.Index(tc.stmt, tc.arg)
		var at *analysis.TypeError
		for i := range errs {
			if strings.Contains(errs[i].Message, tc.want) {
				at = &errs[i]
				break
			}
		}
		if at.Line != line || at.Col != col {
			t.Errorf("%s: error at %d:%d, want %d:%d (%q)", tc.stmt, at.Line, at.Col, line, col, tc.arg)
		}
	}
}

// The mirror: the right types in those slots check, and so do the two
// failed unifications reportGenericArgMismatch leaves alone: a callback
// whose result a Unit-result parameter discards, inside a generic body
// (walk's `Iter.each(xs, fn _x -> 5)`), and a patch whose Partial<self> is
// not solved yet.
func TestGenericSlotConflict_MatchingArgumentsAreAccepted(t *testing.T) {
	for _, stmt := range []string{
		`x = weight((10.0, "x"))`,
		`x = weight((10.0, 1))`,
		`x = nested(((10.0, "x"), 1))`,
		`x = rest([(10.0, "x"), (-1.5, "y")])`,
		// A literal in a list element's subtype slot beside a T takes the
		// subtype, as it does in a tuple argument's.
		`x = weights([(1.0, "x"), (2.5, "y")])`,
		`x = weight_vector([(1.0, "x"), (2.5, "y")])`,
		`x = weight_vector(Vector[(1.0, "x")])`,
		`x = weight_set(Set[(1.0, "x"), (2.5, "y")])`,
		`x = weight_map({1.0 => "x", 2.5 => "y"})`,
		`x = floats([10.0], 1)`,
		`x = option(Some(10.0), 1)`,
		`x = result?(Ok(10.0))`,
		`x = record({w: 10.0, t: 1})`,
		`x = first((Point{x: 1}, "x"))`,
		`x = label(("a", Size{w: 1}))`,
		`x = walk([1, 2])`,
		// A patch named before the struct that solves its Partial<self>.
		`x = Struct.update(updates: {x: 2}, original: Point{x: 1})`,
		`x = Generator.weighted([(-10.0, "bad")])`,
	} {
		src, _ := genericSlotSource(stmt)
		_, errs := checkSourceWithStdlib(src)
		expectNoStdlibErrors(t, errs)
	}
}
