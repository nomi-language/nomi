package analysis_test

import (
	"testing"
)

// A call form inside a call form is one error, at the argument that made
// it. Where the inner call form refuses its own argument, that is the error,
// and the outer one says nothing more. Where the inner call form is
// admitted, with `m = 5` in range of Small's rule (spec §4 *Value ranges*),
// it builds a Small computed when the program runs, and the outer call
// form's refusal of that value stands on the whole argument, `Small(m)`,
// never at a position inside it.

const nestedCallFormDecls = `subtype Small Int
    when fn n -> n < 100
end

type Percent Small
    when fn n -> n <= 50
end

subtype Smallest Small
    when fn n -> n < 10
end

struct Span
    low:  Int
    high: Int
    when fn span -> span.low <= span.high
end

enum Amount
    embeds Span
    embeds Percent
end

fn pct() -> Percent
    Percent(Small(5))
end

fn rec() -> {low: Int, high: Int}
    {low: 1, high: 2}
end

fn span() -> Span
    Span{low: 1, high: 2}
end

`

func TestNestedCallForm_TheInnerCallFormAloneIsAdmittedOrItsOneError(t *testing.T) {
	// `Small(m)` with `m = 5` bound above is a Small: its range proves the
	// rule, so it reports nothing.
	if _, errs := checkSubtypeLits(nestedCallFormDecls + "fn f()\n    m = 5\n    _a = Small(m)\nend\n"); len(errs) != 0 {
		t.Fatalf("the checker rejects `Small(m)` with m = 5: %v", errs)
	}
	// With `n` an Int nothing is known of, it is Small's error, alone and
	// under the outer call form, at `n`.
	const want = "Small(...) takes a literal: Small is a subtype, and an Int computed when the program runs may not satisfy its rule"
	for _, form := range []string{"Small(n)", "Percent(Small(n))", "Smallest(Small(n))", "Amount.Percent(Small(n))"} {
		src := nestedCallFormDecls + "fn f(n: Int)\n    _a = " + form + "\nend\n"
		_, errs := checkSubtypeLits(src)
		if len(errs) == 0 {
			t.Fatalf("the checker admits `%s`; want %q", form, want)
		}
		line, col := sourcePos(t, src, "n)")
		if len(errs) != 1 || errs[0].Message != want || errs[0].Line != line || errs[0].Col != col {
			t.Errorf("`%s`: errors %v, want the one %q at %d:%d", form, errs, want, line, col)
		}
	}
}

func TestNestedCallForm_ARefusalStandsOnTheWholeArgument(t *testing.T) {
	const computed = ": Percent is a validated type, and a Small computed when the program runs may not satisfy its rule `fn n -> n <= 50`"
	const record = ": Span is a validated struct, and a record computed when the program runs may not satisfy its rule"
	for _, tc := range []struct{ name, form, arg, want string }{
		{"a call form admitted by its range, under a validated type", "Percent(Small(m))", "Small(m)", "Percent(...) takes a literal" + computed},
		{"under a subtype", "Smallest(Small(m))", "Small(m)",
			"Smallest(...) takes a literal: Smallest is a subtype, and a Small computed when the program runs may not satisfy its rule"},
		{"through an enum that embeds the type", "Amount.Percent(Small(m))", "Small(m)", "Amount.Percent(...) takes a literal" + computed},
		{"piped", "m |> Small() |> Percent()", "m |> Small()", "Percent(...) takes a literal" + computed},
		{"an operation", "Small(n + 1)", "n + 1",
			"Small(...) takes a literal: Small is a subtype, and an Int computed when the program runs may not satisfy its rule"},
		{"a call that answers the type already", "Percent(pct())", "pct()", "Percent(...) is not needed: `pct()` is already a Percent"},
		{"a call that answers the type already, through an enum", "Amount.Percent(pct())", "pct()",
			"Amount.Percent constructs a Percent with Amount.Percent(<Small>); this argument is already a Percent — use it where an Amount is expected and it widens"},
		{"a call that answers a record, for a validated struct", "Span(rec())", "rec()", "Span(...) takes a literal" + record},
		{"a call that answers a record, through an enum", "Amount.Span(rec())", "rec()", "Amount.Span(...) takes a literal" + record},
		{"a call that answers the struct already", "Span(span())", "span()", "Span(...) is not needed: `span()` is already a Span"},
		{"a call that answers the struct already, through an enum", "Amount.Span(span())", "span()",
			"Amount.Span constructs a Span with Amount.Span{...} or Amount.Span({...}); this argument is already a Span — use it where an Amount is expected and it widens"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := nestedCallFormDecls + "fn f(n: Int)\n    m = 5\n    _a = " + tc.form + "\nend\n"
			_, errs := checkSubtypeLits(src)
			errs = withoutUnusedBindingErrors(errs)
			if len(errs) == 0 {
				t.Fatalf("the checker admits `%s`; want %q", tc.form, tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
			line, col := sourcePos(t, src, "= "+tc.form)
			col += 2 + indexOf(t, tc.form, tc.arg)
			e := errs[0]
			if e.Line != line || e.Col != col || e.EndLine != line || e.EndCol != col+len(tc.arg) {
				t.Errorf("the error stands at %d:%d to %d:%d, want on `%s`, %d:%d to %d:%d",
					e.Line, e.Col, e.EndLine, e.EndCol, tc.arg, line, col, line, col+len(tc.arg))
			}
		})
	}
}

// indexOf is where part starts in text.
func indexOf(t *testing.T, text, part string) int {
	t.Helper()
	for i := 0; i+len(part) <= len(text); i++ {
		if text[i:i+len(part)] == part {
			return i
		}
	}
	t.Fatalf("%q is not in %q", part, text)
	return 0
}

// A literal of a type with a rule whose part is a call form's computed
// argument is that call form's one error: the literal finds the same part
// and adds nothing, whether the part is a name or an operation.
func TestNestedCallForm_ALiteralAddsNothingToItsPartsRefusal(t *testing.T) {
	const decls = nestedCallFormDecls + "subtype Pair List<Small>\n    when fn xs -> List.length(xs) == 2\nend\n\n"
	for _, tc := range []struct{ form, arg, got string }{
		{"[Small(n), Small(1)]", "n", "an Int"},
		{"[Small(n + 1), Small(1)]", "n + 1", "an Int"},
		{"[Small(Int.abs(n)), Small(1)]", "Int.abs(n)", "a NonNegativeInt"},
	} {
		want := "Small(...) takes a literal: Small is a subtype, and " + tc.got + " computed when the program runs may not satisfy its rule"
		src := decls + "fn f(n: Int)\n    _a: Pair = " + tc.form + "\nend\n"
		_, errs := checkSubtypeLits(src)
		if len(errs) == 0 {
			t.Fatalf("the checker admits `%s`; want %q", tc.form, want)
		}
		line, col := sourcePos(t, src, tc.form)
		col += indexOf(t, tc.form, tc.arg)
		if len(errs) != 1 || errs[0].Message != want || errs[0].Line != line || errs[0].Col != col {
			t.Errorf("`%s`: errors %v, want the one %q at %d:%d", tc.form, errs, want, line, col)
		}
	}
}

// An argument a constructor refuses for its type or its fields is refused
// on its whole extent, as a call form's refusal of a computed value is: a
// call is underlined from its callee, not from its parenthesis, piped or
// not, by the type's own name and through an enum that embeds a struct.
func TestNestedCallForm_AnArgumentOfTheWrongTypeStandsOnTheWholeArgument(t *testing.T) {
	const decls = `type Id Int end

type UserId Int end

subtype Admin UserId
    when fn UserId(n) -> n < 10
end

subtype Asc (Int, Int)
    when fn p -> p.first <= p.second
end

struct Point
    x: Int
    y: Int
end

enum Amount
    embeds Point
    Zero
end

fn name() -> String
    "a"
end

fn bad() -> {x: String, y: Int}
    {x: "a", y: 1}
end

fn more() -> {x: Int, y: Int, z: Int}
    {x: 1, y: 1, z: 1}
end

fn onlyx() -> {x: Int}
    {x: 1}
end

fn num() -> Int
    1
end

`
	for _, tc := range []struct{ name, form, arg, want string }{
		{"a value of another type than a distinct type wraps", "Id(name())", "name()", "Id wraps Int, so Id(...) takes an Int; got String"},
		{"piped", "name() |> Id()", "name()", "Id wraps Int, so Id(...) takes an Int; got String"},
		{"a record with a field of another type", "Point(bad())", "bad()", "field 'x' of Point: expected Int, got String"},
		{"a record with a field the struct lacks", "Point(more())", "more()", "Point has no field 'z'"},
		{"a record that leaves a field out", "Point(onlyx())", "onlyx()", "missing field 'y' of Point"},
		{"a value that is no record, through an enum", "Amount.Point(num())", "num()", "Amount.Point expects an anonymous struct literal {...} matching its fields, got Int"},
		{"a literal of another shape than a subtype's base", "Asc([1, 2])", "[1, 2]", "type mismatch: expected Asc, got List<Int>"},
		{"a literal of what the type a subtype narrows wraps", "Admin(-5)", "-5", "type mismatch: expected Admin, got Int"},
	} {
		t.Run(tc.name, func(t *testing.T) {
			src := decls + "fn main()\n    _a = " + tc.form + "\nend\n"
			_, errs := checkSubtypeLits(src)
			if len(errs) == 0 {
				t.Fatalf("the checker admits `%s`; want %q", tc.form, tc.want)
			}
			if len(errs) != 1 || errs[0].Message != tc.want {
				t.Fatalf("errors %v, want the one %q", errs, tc.want)
			}
			line, col := sourcePos(t, src, "= "+tc.form)
			col += 2 + indexOf(t, tc.form, tc.arg)
			e := errs[0]
			if e.Line != line || e.Col != col || e.EndLine != line || e.EndCol != col+len(tc.arg) {
				t.Errorf("the error stands at %d:%d to %d:%d, want on `%s`, %d:%d to %d:%d",
					e.Line, e.Col, e.EndLine, e.EndCol, tc.arg, line, col, line, col+len(tc.arg))
			}
		})
	}
}
