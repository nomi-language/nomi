package analysis_test

import (
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/analysis"
	"github.com/nomi-language/nomi/internal/ast"
)

// A `type` with a rule over a validated type is built from a literal of
// the type it wraps, checked against that type's rule and then its own
// (spec §4 *Validated types*). The checker records the literal with a step
// per rule, and each step's check reads the value its `try_from` takes:
// the wrapped type's reads what that type is written as, and the outer
// type's reads the wrapped type.

const validatedOverValidated = `type A List<Int> when fn xs -> List.length(xs) < 3

type B A when fn a -> a != A[]

subtype Short List<Int> when fn xs -> List.length(xs) < 5

type E Short when fn xs -> List.length(xs) > 0

type F E when fn e -> e != E[7]

type N Int when fn n -> n > 0

type M N when fn n -> n != N(7)

`

func TestValidatedOverValidated_ALiteralIsRecordedForBothRules(t *testing.T) {
	for _, tc := range []struct {
		name, src, as string
		// steps are each step's type and the type its check reads, "" for
		// a `try_from` called by name.
		steps [][2]string
	}{
		{"the unnamed literal of the wrapped type", "fn main()\n    _b = B([1, 2])\nend\n", "B",
			[][2]string{{"A", "List<Int>"}, {"B", "A"}}},
		{"the named literal of the wrapped type", "fn main()\n    _b = B(A[1])\nend\n", "B",
			[][2]string{{"A", "List<Int>"}, {"B", "A"}}},
		{"over a type over a subtype", "fn main()\n    _f = F([1])\nend\n", "F",
			[][2]string{{"Short", ""}, {"E", "List<Int>"}, {"F", "E"}}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			fa, errs := checkSubtypeLits(validatedOverValidated + tc.src)
			if len(errs) != 0 {
				t.Fatalf("the checker rejects this: %v", errs)
			}
			var rec *analysis.SubtypeLiteral
			for _, r := range fa.SubtypeLiterals {
				if analysis.Elaborate(r.Type).String() == tc.as {
					rec = r
				}
			}
			if rec == nil {
				t.Fatalf("no literal is recorded as %s: %v", tc.as, recordedLiterals(t, fa))
			}
			if len(rec.Steps) != len(tc.steps) {
				t.Fatalf("%d steps, want %d", len(rec.Steps), len(tc.steps))
			}
			for i, step := range rec.Steps {
				reads := ""
				if call, ok := step.Check.(*ast.Call); ok {
					arg := call.Args[0].(*ast.Ident)
					sym := fa.References[analysis.Pos{Line: arg.Line, Col: arg.Col}]
					if sym == nil || sym.Type == nil {
						t.Fatalf("step %d's check has no typed argument", i)
					}
					reads = analysis.Elaborate(sym.Type).String()
				}
				if got := [2]string{analysis.Elaborate(step.Type).String(), reads}; got != tc.steps[i] {
					t.Errorf("step %d = %v, want %v", i, got, tc.steps[i])
				}
			}
		})
	}
}

// What is no literal of the wrapped type is refused: a value computed when
// the program runs, with the help that names `try_from`, and a literal of
// another shape, as a mismatch.
func TestValidatedOverValidated_OtherValuesAreRefused(t *testing.T) {
	for _, tc := range []struct{ name, src, at, want, help string }{
		{"a value of the wrapped type", "fn f(a: A) -> B\n    B(a)\nend\n", "a)",
			"B(...) takes a literal: B is a validated type, and an A computed when the program runs may not satisfy its rule `fn a -> a != A[]`",
			"check the value with `B.try_from(a)`, an `Option<B>`"},
		{"a literal with a computed part", "fn f(n: Int) -> B\n    B([1, n])\nend\n", "n]",
			"B(...) takes a literal: B is a validated type, and a value computed when the program runs may not satisfy its rule `fn a -> a != A[]`",
			"check the value with `B.try_from([1, n])`, an `Option<B>`"},
		{"a scalar where the wrapped type has no unnamed literal", "fn f() -> M\n    M(5)\nend\n", "5)",
			"type mismatch: expected M, got Int", ""},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := validatedOverValidated + tc.src
			fa, errs := checkSubtypeLits(src)
			if len(errs) != 1 {
				t.Fatalf("errors = %v, want one: this is admitted or refused twice", errs)
			}
			e := errs[0]
			line, col := sourcePos(t, src, tc.at)
			if e.Message != tc.want || e.Line != line || e.Col != col {
				t.Errorf("error = %d:%d %q, want %d:%d %q", e.Line, e.Col, e.Message, line, col, tc.want)
			}
			if help := strings.Join(e.Hints, "\n"); help != tc.help {
				t.Errorf("help = %q, want %q", help, tc.help)
			}
			// The rules of the declarations hold the literals `A[]`, `E[7]`
			// and `N(7)`, and nothing else is recorded.
			if got := strings.Join(recordedLiterals(t, fa), ", "); got != "A, E, N" {
				t.Errorf("recorded literals of %q, want only the declarations' own", got)
			}
		})
	}
}
