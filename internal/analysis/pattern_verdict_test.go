package analysis_test

import (
	"testing"
)

// A pattern with an error of its own draws no verdict about whether it can
// fail: the position that needs a pattern that can fail (a pattern `if`, a
// binding with `else`, an `is` test), or one that cannot (a binding with no
// `else`), says nothing more until the error is fixed. One rule decides it
// for every position and every kind of pattern error (patternVerdict).

const patternVerdictDecls = `struct Point
    x: Int
    y: Int
end

struct Other
    x: Int
    y: Int
end

type Id Int end

type Tag Int end

`

func TestPatternVerdict_APatternWithAnErrorIsOneError(t *testing.T) {
	const wrongStruct = "struct pattern names Other, but the value is a Point"
	const wrongType = "pattern names Tag, but the value is an Id"
	const noField = "field z not found in type Point"
	const arity = "tuple pattern has 3 elements but expected 2"
	for _, tc := range []struct{ name, sig, body, want string }{
		{"the wrong struct in a pattern `if`", "p: Point", "if Other{x:, y:} = p then x + y else 0", wrongStruct},
		{"the wrong struct in a binding with `else`", "p: Point", "Other{x:, y:} = p else return 0\n    x + y", wrongStruct},
		{"the wrong struct in a binding", "p: Point", "Other{x:, y:} = p\n    x + y", wrongStruct},
		{"the wrong struct with a literal field in a binding", "p: Point", "Other{x: 1, y:} = p\n    y", wrongStruct},
		{"the wrong struct in an `is` test", "p: Point", "if p is Other{x: _, y: _} then 1 else 0", wrongStruct},
		{"the wrong type in a pattern `if`", "i: Id", "if Tag(n) = i then n else 0", wrongType},
		{"the wrong type in a binding with `else`", "i: Id", "Tag(n) = i else return 0\n    n", wrongType},
		{"an unknown field in a pattern `if`", "p: Point", "if {x:, z:} = p then x + z else 0", noField},
		{"an unknown field of the named struct in a pattern `if`", "p: Point", "if Point{x:, z:} = p then x + z else 0", noField},
		{"an unknown field in a binding with `else`", "p: Point", "{x:, z:} = p else return 0\n    x + z", noField},
		{"a tuple of another length in a pattern `if`", "t: (Int, Int)", "if (a, b, c) = t then a + b + c else 0", arity},
		{"a tuple of another length in a binding with `else`", "t: (Int, Int)", "(a, b, c) = t else return 0\n    a + b + c", arity},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(patternVerdictDecls + "fn f(" + tc.sig + ") -> Int\n    " + tc.body + "\nend\n")
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
		})
	}
}

// A pattern with no error of its own keeps its verdict in each position.
func TestPatternVerdict_ASoundPatternIsStillJudged(t *testing.T) {
	for _, tc := range []struct{ name, sig, body, want string }{
		{"a pattern `if` that always matches", "p: Point", "if Point{x:, y:} = p then x + y else 0",
			"this pattern always matches a value of type Point, so the `if` has nothing to test; bind it on its own line with `pattern = value`"},
		{"a binding with `else` that always matches", "p: Point", "Point{x:, y:} = p else return 0\n    x + y",
			"this pattern always matches; remove the else"},
		{"a binding that can fail", "p: Point", "Point{x: 1, y:} = p\n    y",
			"this pattern can fail to match a value of type Point; add `else` to handle a value it does not match, or match it with `case` or `if Pattern = expr`"},
		{"an `is` test that always matches", "p: Point", "if p is Point{x: _, y: _} then 1 else 0",
			"`Point{x: _, y: _}` matches every value of type Point, so this test is always True"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, errs := checkSubtypeLits(patternVerdictDecls + "fn f(" + tc.sig + ") -> Int\n    " + tc.body + "\nend\n")
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits this; want %q", tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
		})
	}
	// And one that can fail where it must, or cannot where it must not,
	// checks.
	const ok = patternVerdictDecls + `fn f(p: Point) -> Int
    if Point{x: 1, y:} = p then y else 0
end

fn g(p: Point) -> Int
    Point{x: 1, y:} = p else return 0
    y
end

fn h(p: Point) -> Int
    Point{x:, y:} = p
    x + y
end

fn k?(p: Point) -> Bool
    p is Point{x: 1, y: _}
end
`
	if _, errs := checkSubtypeLits(ok); len(errs) != 0 {
		t.Fatalf("the checker rejects sound patterns: %v", errs)
	}
}
