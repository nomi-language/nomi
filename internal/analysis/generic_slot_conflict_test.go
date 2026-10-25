package analysis_test

import (
	"strings"
	"testing"
)

// An Int never fills a Float slot of a generic parameter (concreteSlotConflict).
// The permissive fallback for generic argument mismatches dropped the failed
// unification of `#(Float, T)` with `#(Int, String)`, so `weight(#(10, "x"))`
// checked and the IR builder then declined the call; the same argument to a
// parameter with no type parameter in it was rejected.

const genericSlotDecls = `fn weight<T>(pair: #(Float, T)) -> Float {
    pair.0
}

fn nested<T>(pair: #(#(Float, T), Int)) -> Float {
    pair.0.0
}

fn rest<T>(pairs: List<#(Float, T)>) -> Int {
    _ = pairs
    0
}

fn floats<T>(xs: List<Float>, tag: T) -> T {
    _ = xs
    tag
}

fn maybe<T>(m: Maybe<Float>, tag: T) -> T {
    _ = m
    tag
}

fn result<T>(r: Result<Float, T>) -> Bool {
    Result.ok?(r)
}

fn record<T>(r: #{w: Float, t: T}) -> Float {
    r.w
}

`

func genericSlotSource(stmt string) string {
	imports := ""
	if strings.Contains(stmt, "Generator.") {
		imports = "import std/random.Generator\n\n"
	}
	return imports + genericSlotDecls + "fn main() {\n    " + stmt + "\n    _ = x\n}\n"
}

func TestGenericSlotConflict_IntInAFloatSlotIsRejected(t *testing.T) {
	for _, tc := range []struct {
		stmt string
		want string
	}{
		{`x = weight(#(10, "x"))`, "argument 1: expected #(Float, T), got #(Int, String)"},
		{`x = nested(#(#(10, "x"), 1))`, "argument 1: expected #(#(Float, T), Int), got #(#(Int, String), Int)"},
		{`x = rest([#(10, "x")])`, "argument 1: expected List<#(Float, T)>, got List<#(Int, String)>"},
		{`x = result(Ok(10))`, "argument 1: expected Result<Float, T>, got Result<Int, _>"},
		{`x = Generator.weighted(#(-10, "bad"), [])`, "argument 1: expected #(Float, T), got #(Int, String)"},
		// Already rejected before concreteSlotConflict: a concrete parameter
		// beside a generic one, a record parameter, and a rest list once
		// the first argument has solved T.
		{`x = floats([10], 1)`, "list element type mismatch: expected Float, got Int"},
		{`x = maybe(Some(10), 1)`, "argument 1: expected Maybe<Float>, got Maybe<Int>"},
		{`x = record(#{w: 10, t: 1})`, "argument 1: expected #{w: Float, t: T}, got #{w: Int, t: Int}"},
		{`x = Generator.weighted(#(-10.0, "bad"), [#(1, "x")])`, "list element type mismatch: expected #(Float, String), got #(Int, String)"},
	} {
		_, errs := checkSourceWithStdlib(genericSlotSource(tc.stmt))
		expectStdlibError(t, errs, tc.want)
	}
}

// The mirror: Floats in those slots check, and so do type parameters solved
// to Int beside them.
func TestGenericSlotConflict_FloatInAFloatSlotIsAccepted(t *testing.T) {
	for _, stmt := range []string{
		`x = weight(#(10.0, "x"))`,
		`x = weight(#(10.0, 1))`,
		`x = nested(#(#(10.0, "x"), 1))`,
		`x = rest([#(10.0, "x"), #(-1.5, "y")])`,
		`x = floats([10.0], 1)`,
		`x = maybe(Some(10.0), 1)`,
		`x = result(Ok(10.0))`,
		`x = record(#{w: 10.0, t: 1})`,
		`x = Generator.weighted(#(-10.0, "bad"), [])`,
	} {
		_, errs := checkSourceWithStdlib(genericSlotSource(stmt))
		expectNoStdlibErrors(t, errs)
	}
}
