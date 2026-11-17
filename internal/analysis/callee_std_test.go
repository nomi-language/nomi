package analysis_test

import (
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

const calleeStdSrc = `import std::maybe.Maybe.{with_default}
import std::maybe.Maybe as Optional
import std::duration.Duration

fn qualified() -> Int
    Maybe.with_default(Some(1), 0)
end

fn selective() -> Int
    with_default(Some(1), 0)
end

fn aliased() -> Int
    Optional.with_default(Some(1), 0)
end

fn module_owner() -> Duration
    Duration.seconds(1)
end

fn own_default(m: Int) -> Int
    m
end

fn own() -> Int
    own_default(1)
end
`

// TestCalleeStd_IsTheDeclarations: a call of a std function records which
// std function it is from the declaration, so the qualified spelling, a
// selective import and an alias name the same one; a call of a program's
// own function records none.
func TestCalleeStd_IsTheDeclarations(t *testing.T) {
	fa, errs := checkEntry(t, calleeStdSrc)
	if len(errs) > 0 {
		t.Fatalf("the checker rejects this source: %v", errs)
	}
	byLine := map[int]analysis.StdFunc{}
	for n, rc := range fa.Calls {
		if call, ok := n.(*ast.Call); ok && rc.Callee.Kind == analysis.CalleeFunction {
			byLine[call.Line] = rc.Callee.Std
		}
	}
	withDefault := analysis.StdFunc{Module: "std/maybe", Owner: "Maybe", Name: "with_default"}
	want := map[int]analysis.StdFunc{
		6:  withDefault,
		10: withDefault,
		14: withDefault,
		18: {Module: "std/duration", Owner: "Duration", Name: "seconds"},
		26: {},
	}
	for line, w := range want {
		if got, ok := byLine[line]; !ok || got != w {
			t.Errorf("line %d: Callee.Std %+v (recorded %v), want %+v", line, got, ok, w)
		}
	}
}

// TestCalleeQualifier_IsTheDeclarations: a qualified call records what its
// qualifier resolves to by declaration, so an import alias names the type
// it aliases; the method is the declared name the call reaches there.
func TestCalleeQualifier_IsTheDeclarations(t *testing.T) {
	fa, errs := checkEntry(t, calleeStdSrc)
	if len(errs) > 0 {
		t.Fatalf("the checker rejects this source: %v", errs)
	}
	type got struct {
		kind   analysis.QualifierKind
		std    analysis.StdType
		method string
	}
	byLine := map[int]got{}
	for n, rc := range fa.Calls {
		if call, ok := n.(*ast.Call); ok && rc.Callee.Kind == analysis.CalleeFunction {
			byLine[call.Line] = got{rc.Callee.Qualifier.Kind, rc.Callee.Qualifier.Std, rc.Callee.Method}
		}
	}
	maybe := got{analysis.QualType, analysis.StdType{Module: "std/maybe", Name: "Maybe"}, "with_default"}
	want := map[int]got{
		6:  maybe,
		10: {method: "with_default"},
		14: maybe,
		18: {analysis.QualType, analysis.StdType{Module: "std/duration", Name: "Duration"}, "seconds"},
		26: {},
	}
	for line, w := range want {
		if g := byLine[line]; g != w {
			t.Errorf("line %d: qualifier %+v, want %+v", line, g, w)
		}
	}
}

// TestCalleeOwnerAndFor: a bare call of a type's function records the type
// it is declared under as its owner, which is what it is routed by; an
// interface function called through the interface records the type it is
// called for.
func TestCalleeOwnerAndFor(t *testing.T) {
	fa, errs := checkEntry(t, `import std::maybe.Maybe.{with_default}
import std::json.{Json, FromJson}

fn bare() -> Int
    with_default(Some(1), 0)
end

fn turbofish(j: Json) -> Bool
    FromJson.from_json<Int>(j) == Ok(1)
end
`)
	if len(errs) > 0 {
		t.Fatalf("the checker rejects this source: %v", errs)
	}
	var owner analysis.Qualifier
	var forType string
	for n, rc := range fa.Calls {
		call, ok := n.(*ast.Call)
		if !ok {
			continue
		}
		switch call.Line {
		case 5:
			if rc.Callee.Kind == analysis.CalleeFunction {
				owner = rc.Callee.RouteOwner()
			}
		case 9:
			if rc.Callee.For != nil {
				forType = rc.Callee.For.String()
			}
		}
	}
	if owner.Kind != analysis.QualType || owner.Std != (analysis.StdType{Module: "std/maybe", Name: "Maybe"}) {
		t.Errorf("bare with_default: routed by %+v, want std/maybe's Maybe", owner)
	}
	if forType != "Int" {
		t.Errorf("FromJson.from_json<Int>: for %q, want Int", forType)
	}
}
