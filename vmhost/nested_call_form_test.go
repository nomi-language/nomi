package vmhost

import (
	"context"
	"strings"
	"testing"
)

// A call form inside a call form is one diagnostic. `Small(m)` with `m = 5`
// is admitted by its range and runs. Under a validated type it is a Small
// computed when the program runs, which that type's call form refuses on
// the whole argument, `Small(m)`. With an Int nothing is known of, the one
// diagnostic is Small's, at the Int.
func TestCallForm_ANestedCallFormIsOneDiagnosticAtItsArgument(t *testing.T) {
	const decls = `subtype Small Int
    when fn n -> n < 100
end

type Percent Small
    when fn n -> n <= 50
end

`
	const sound = `fn main()
    m = 5
    dbg Small(m)
    dbg Percent(Small(5))
    dbg Percent.option_from(Small(m))
end
`
	p, err := LoadSource("main", decls+sound)
	if err != nil {
		t.Fatalf("the front end or the literal checks reject this: %v", err)
	}
	var out strings.Builder
	if err := p.Run(context.Background(), &out, nil, false); err != nil {
		t.Fatal(err)
	}
	want := strings.Join([]string{
		`dbg line 11: Small(m) = 5`,
		`dbg line 12: Percent(Small(5)) = Percent(5)`,
		`dbg line 13: Percent.option_from(Small(m)) = Some(Percent(5))`,
	}, "\n") + "\n"
	if out.String() != want {
		t.Errorf("output =\n%s\nwant\n%s", out.String(), want)
	}

	for _, tc := range []struct{ name, src, at, want string }{
		{"the inner call form is admitted", "fn main()\n    m = 5\n    dbg Percent(Small(m))\nend\n", "Small(m)",
			"Percent(...) takes a literal: Percent is a validated type, and a Small computed when the program runs may not satisfy its rule `fn n -> n <= 50`"},
		{"the inner call form is admitted, piped", "fn main()\n    m = 5\n    m |> Small() |> Percent() |> dbg\nend\n", "m |> Small()",
			"Percent(...) takes a literal: Percent is a validated type, and a Small computed when the program runs may not satisfy its rule `fn n -> n <= 50`"},
		{"the inner call form refuses its argument", "fn f(n: Int) -> Percent\n    Percent(Small(n))\nend\n\nfn main()\n    dbg f(1)\nend\n", "n)",
			"Small(...) takes a literal: Small is a subtype, and an Int computed when the program runs may not satisfy its rule"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := decls + tc.src
			ds := literalDiagnostics(t, src)
			if len(ds) != 1 || ds[0].Message != tc.want {
				t.Fatalf("diagnostics = %v, want one reading %q", ds, tc.want)
			}
			i := strings.Index(src, tc.at)
			line, col := strings.Count(src[:i], "\n")+1, i-strings.LastIndex(src[:i], "\n")
			end := col + len(tc.at)
			if tc.at == "n)" {
				end = col + 1
			}
			if d := ds[0]; d.Line != line || d.Col != col || d.EndCol != end {
				t.Errorf("the diagnostic stands at %d:%d to column %d, want %d:%d to column %d", d.Line, d.Col, d.EndCol, line, col, end)
			}
		})
	}
}

// A literal written as a call form that breaks a rule is reported on the
// whole call, from the type's name: `Held({low: 4, high: 3})`, not from its
// parenthesis, where a subtype of the type is expected and as a tuple
// subtype's elements.
func TestCallForm_ALiteralThatIsACallBreaksItsRuleOnTheWholeCall(t *testing.T) {
	const decls = `struct Span
    low: Int
    high: Int
    when fn span -> span.low <= span.high
end

type Held Span
    when fn s -> s.low > 0
end

subtype Low Held
    when fn Held(s) -> s.low < 5
end

subtype Asc (Int, Int)
    when fn p -> p.first <= p.second
end

`
	for _, tc := range []struct{ name, body, at string }{
		{"a type's call form where a subtype of it is expected", "    l: Low = Held({low: 4, high: 3})\n    dbg l\n", "Held({low: 4, high: 3})"},
		{"the subtype's call form on it", "    dbg Low(Held({low: 7, high: 9}))\n", "Held({low: 7, high: 9})"},
		{"a tuple subtype's elements", "    dbg Asc(3, 1)\n", "Asc(3, 1)"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := decls + "fn main()\n" + tc.body + "end\n"
			ds := literalDiagnostics(t, src)
			if len(ds) != 1 || !strings.Contains(ds[0].Message, "literal breaks") {
				t.Fatalf("diagnostics = %v, want one saying the literal breaks a rule", ds)
			}
			i := strings.Index(src, tc.at)
			line, col := strings.Count(src[:i], "\n")+1, i-strings.LastIndex(src[:i], "\n")
			if d := ds[0]; d.Line != line || d.Col != col || d.EndLine != line || d.EndCol != col+len(tc.at) {
				t.Errorf("the diagnostic stands at %d:%d to %d:%d, want on `%s`, %d:%d to %d:%d", d.Line, d.Col, d.EndLine, d.EndCol, tc.at, line, col, line, col+len(tc.at))
			}
		})
	}
}
