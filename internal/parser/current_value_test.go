package parser

import (
	"fmt"
	"strings"
	"testing"

	"github.com/nomi-language/nomi/internal/ast"
)

// A bare `..` is the spread of an update literal with no head: the value
// already at the field or key the literal is written at. The parser gives it
// its own node, *ast.CurrentValue, at the `..`, and leaves the question of
// whether the position has a current value to the checker.

func TestParseCurrentValue_Struct(t *testing.T) {
	for _, src := range []string{
		`{.., city: "NYC"}`,
		`{.., city: "NYC",}`,
		`{.., city:}`,
		"{\n  ..,\n  city: \"NYC\",\n}",
		"{\n  .., // keep\n  city: \"NYC\",\n}",
		`{..}`,
	} {
		t.Run(src, func(t *testing.T) {
			lit, ok := parseExpr(t, src).(*ast.StructLit)
			if !ok {
				t.Fatalf("%q: want *ast.StructLit", src)
			}
			cv, ok := lit.Spread.(*ast.CurrentValue)
			if !ok {
				t.Fatalf("%q: spread = %T, want *ast.CurrentValue", src, lit.Spread)
			}
			if cv.Line != lit.SpreadLine || cv.Col != lit.SpreadCol || cv.Line == 0 {
				t.Errorf("%q: CurrentValue at %d:%d, spread at %d:%d", src, cv.Line, cv.Col, lit.SpreadLine, lit.SpreadCol)
			}
		})
	}
}

func TestParseCurrentValue_Map(t *testing.T) {
	lit, ok := parseExpr(t, `{.., "city" => "Atlanta"}`).(*ast.MapLit)
	if !ok {
		t.Fatalf("want *ast.MapLit")
	}
	if len(lit.Spreads) != 1 || len(lit.Entries) != 1 {
		t.Fatalf("spreads = %d, entries = %d", len(lit.Spreads), len(lit.Entries))
	}
	if _, ok := lit.Spreads[0].Head.(*ast.CurrentValue); !ok {
		t.Fatalf("spread = %T", lit.Spreads[0].Head)
	}
}

func TestParseCurrentValue_List(t *testing.T) {
	for _, src := range []string{`[t, ..]`, `[a, b, ..]`, "[\n  t,\n  ..\n]", `[.., 1]`, `[..]`} {
		lit, ok := parseExpr(t, src).(*ast.ListLit)
		if !ok {
			t.Fatalf("%q: want *ast.ListLit", src)
		}
		if len(lit.Spreads) != 1 {
			t.Fatalf("%q: %d spreads", src, len(lit.Spreads))
		}
		if _, ok := lit.Spreads[0].Head.(*ast.CurrentValue); !ok {
			t.Fatalf("%q: spread = %T", src, lit.Spreads[0].Head)
		}
	}
}

func TestParseSetSpread(t *testing.T) {
	cases := []struct {
		src    string
		spread string
		items  int
	}{
		{`Set[.., 3]`, "*ast.CurrentValue", 1},
		{`Set[..s, 3, 4]`, "*ast.Ident", 2},
		{`Set[..f(x), 3]`, "*ast.Call", 1},
		{"Set[\n  // note\n  ..,\n  3,\n]", "*ast.CurrentValue", 1},
		{`Set[1, ..s]`, "*ast.Ident", 1},
		{`Set[1, 2]`, "", 2},
	}
	for _, tc := range cases {
		t.Run(tc.src, func(t *testing.T) {
			lit, ok := parseExpr(t, tc.src).(*ast.ListLit)
			if !ok {
				t.Fatalf("want *ast.ListLit")
			}
			got := ""
			if len(lit.Spreads) > 0 {
				got = typeString(lit.Spreads[0].Head)
				if lit.Spreads[0].Line == 0 {
					t.Errorf("spread position unset")
				}
			}
			if got != tc.spread || len(lit.Items) != tc.items {
				t.Errorf("spread %s with %d items, want %s with %d", got, len(lit.Items), tc.spread, tc.items)
			}
		})
	}
}

func TestParseCurrentValue_OnlyFirstInStruct(t *testing.T) {
	err := parseError(t, `{a: 1, ..}`)
	if !strings.Contains(err.Error(), "struct spread `..` must be the first element") {
		t.Errorf("%v", err)
	}
}

// A literal takes one bare `..`: it stands for the one value at its
// position.
func TestParseCurrentValue_OnePerLiteral(t *testing.T) {
	for _, tc := range []struct {
		src, want string
		line, col int
	}{
		{`[.., 1, ..]`, "list literal takes one bare `..`", 1, 9},
		{`Vector[.., 1, ..]`, "list literal takes one bare `..`", 1, 15},
		{`{.., "a" => 1, ..}`, "map literal takes one bare `..`", 1, 16},
	} {
		err := parseError(t, tc.src)
		want := fmt.Sprintf("line %d, col %d: %s", tc.line, tc.col, tc.want)
		if !strings.Contains(err.Error(), want) {
			t.Errorf("%q: %v, want %q", tc.src, err, want)
		}
	}
}

// A vector takes a bare `..` anywhere: `[.., x]` is the old vector then
// x, `[x, ..]` is x then the old vector.
func TestParseVectorCurrentValue(t *testing.T) {
	cases := []struct {
		src   string
		at    int
		items int
	}{
		{`Vector[.., 1]`, 0, 1},
		{`Vector[1, 2, ..]`, 2, 2},
		{`Vector[1, .., 2]`, 1, 2},
		{"Vector[\n  ..,\n  1,\n]", 0, 1},
		{"Vector[\n  1,\n  ..\n]", 1, 1},
	}
	for _, tc := range cases {
		lit, ok := parseExpr(t, tc.src).(*ast.ListLit)
		if !ok {
			t.Fatalf("%q: want *ast.ListLit", tc.src)
		}
		if len(lit.Spreads) != 1 {
			t.Fatalf("%q: %d spreads", tc.src, len(lit.Spreads))
		}
		sp := lit.Spreads[0]
		cv, ok := sp.Head.(*ast.CurrentValue)
		if !ok || sp.At != tc.at || len(lit.Items) != tc.items {
			t.Fatalf("%q: spread %T at=%d items=%d", tc.src, sp.Head, sp.At, len(lit.Items))
		}
		if cv.Line != sp.Line || cv.Col != sp.Col {
			t.Errorf("%q: CurrentValue at %d:%d, spread at %d:%d", tc.src, cv.Line, cv.Col, sp.Line, sp.Col)
		}
	}
}

// TestParseVectorNamedSpread: `[..v, x]` is v then x, `[x, ..v]` is x
// then v. The spread is any expression.
func TestParseVectorNamedSpread(t *testing.T) {
	cases := []struct {
		src       string
		spread    string
		at        int
		items     int
		line, col int
	}{
		{`[..names, "Iris"]`, "Ident", 0, 1, 1, 2},
		{`["Iris", ..names]`, "Ident", 1, 1, 1, 10},
		{`Vector[1, 2, ..f(x)]`, "Call", 2, 2, 1, 14},
		{`[..Team.names(t), 1]`, "Call", 0, 1, 1, 2},
		{`[..Vector[], 1]`, "ListLit", 0, 1, 1, 2},
		{`[..v]`, "Ident", 0, 0, 1, 2},

		{"Vector[\n  ..names,\n  \"Iris\",\n]", "Ident", 0, 1, 2, 3},
		{"Vector[\n  \"Iris\",\n  ..names\n]", "Ident", 1, 1, 3, 3},
	}
	for _, tc := range cases {
		lit, ok := parseExpr(t, tc.src).(*ast.ListLit)
		if !ok {
			t.Fatalf("%q: want *ast.ListLit", tc.src)
		}
		if len(lit.Spreads) != 1 {
			t.Fatalf("%q: %d spreads", tc.src, len(lit.Spreads))
		}
		sp := lit.Spreads[0]
		if got := sp.Head.NodeType(); got != tc.spread || sp.At != tc.at || len(lit.Items) != tc.items {
			t.Fatalf("%q: spread %s at=%d items=%d, want %s at=%d items=%d", tc.src, got, sp.At, len(lit.Items), tc.spread, tc.at, tc.items)
		}
		if sp.Line != tc.line || sp.Col != tc.col {
			t.Errorf("%q: spread at %d:%d, want %d:%d", tc.src, sp.Line, sp.Col, tc.line, tc.col)
		}
	}
}

// olds is the `old`s of n that are the value already at a field or key.
func olds(n ast.Node) []*ast.CurrentValue {
	var out []*ast.CurrentValue
	ast.Inspect(n, func(n ast.Node) bool {
		if cv, ok := n.(*ast.CurrentValue); ok && cv.Operand {
			out = append(out, cv)
		}
		return true
	})
	return out
}

// oldNames is the identifiers named `old` in n.
func oldNames(n ast.Node) int {
	count := 0
	ast.Inspect(n, func(n ast.Node) bool {
		if id, ok := n.(*ast.Ident); ok && id.Name == "old" {
			count++
		}
		return true
	})
	return count
}

// `old` in the value of a field or key of a literal with a spread, at any
// depth, a lambda's body and a nested literal without a spread included,
// is the value already there: an *ast.CurrentValue at the word.
func TestParseOld_InAnUpdateValue(t *testing.T) {
	for _, tc := range []struct {
		src  string
		want int
	}{
		{`{..p, visits: old + 1}`, 1},
		{`{..p, name: String.trim(old)}`, 1},
		{`{..p, tags: old |> List.reverse()}`, 1},
		{`{..p, ok: old == 1 or old > 9}`, 2},
		{`{..p, address: {.., street: rename(old)}}`, 1},
		{`{..p, born: {.., at: {.., street: rename(old)}}}`, 1},
		{`{..p, street: Option.map(m, fn s -> s + old)}`, 1},
		{`{..p, at: Point{x: old.x, y: 0}}`, 1},
		{`{..p, n: old}`, 1},
		{"{..p, n: f(\n  old\n)}", 1},
		{`{..m, "k" => old + 1}`, 1},
		{`{.., "k" => [..old, 1]}`, 1},
		{`{..p, a: {..old, b: 1}}`, 1},
	} {
		t.Run(tc.src, func(t *testing.T) {
			n := parseExpr(t, tc.src)
			got := olds(n)
			if len(got) != tc.want || oldNames(n) != 0 {
				t.Fatalf("%d `old` values and %d names `old`, want %d and 0", len(got), oldNames(n), tc.want)
			}
			if got[0].Line == 0 || got[0].Col == 0 {
				t.Errorf("`old` at %d:%d", got[0].Line, got[0].Col)
			}
		})
	}
}

// Anywhere else `old` is an ordinary name: outside any literal, in a
// literal with no spread, in a spread's head at the top, in a map entry
// before the literal's first spread or a key, a punned field and a named
// argument.
func TestParseOld_ANameElsewhere(t *testing.T) {
	for _, tc := range []struct {
		src   string
		names int
	}{
		{`old + 1`, 1},
		{`{a: old}`, 1},
		{`Point{x: old}`, 1},
		{`[old, ..xs]`, 1},
		{`{..old, a: 1}`, 1},
		{`{"k" => old, ..m}`, 1},
		{`{..m, old => 1}`, 1},
		{`{..p, old:}`, 1},
		{`f(old: 1)`, 0},
	} {
		t.Run(tc.src, func(t *testing.T) {
			n := parseExpr(t, tc.src)
			if got := olds(n); len(got) != 0 || oldNames(n) != tc.names {
				t.Fatalf("%d `old` values and %d names `old`, want 0 and %d", len(got), oldNames(n), tc.names)
			}
		})
	}
}

// A `..` where an operand goes is no value: the error, with its code,
// says to write `old`, and its fix does.
func TestParseDotDotOperand_IsAnError(t *testing.T) {
	for _, tc := range []struct {
		src string
		col int
	}{
		{`{..p, visits: .. + 1}`, 15},
		{`{..p, visits: ..-1}`, 15},
		{`{..p, name: String.trim(..)}`, 25},
		{`{..p, tags: .. |> List.reverse()}`, 13},
		{`{..p, n: ..}`, 10},
		{`{..m, "k" => .. + 1}`, 14},
		{`[.. |> List.reverse()]`, 2},
		{`f(..)`, 3},
		{`x = .. + 1`, 5},
	} {
		t.Run(tc.src, func(t *testing.T) {
			err := parseError(t, tc.src)
			pe, ok := err.(ParseError)
			if !ok {
				t.Fatalf("%T %v, want a ParseError", err, err)
			}
			want := "`..` is not a value: write `old` for the value this field holds"
			if pe.Code != DotDotOperandCode || pe.Message != want || pe.Line != 1 || pe.Col != tc.col {
				t.Fatalf("%d:%d [%s] %q, want 1:%d [%s] %q", pe.Line, pe.Col, pe.Code, pe.Message, tc.col, DotDotOperandCode, want)
			}
			if pe.Fix == nil || len(pe.Fix.Edits) != 1 || pe.Fix.Edits[0].Text != "old" {
				t.Errorf("fix = %+v, want one edit writing `old`", pe.Fix)
			}
		})
	}
}

// A `..` followed by an operand keeps its meanings: a literal's spread,
// a range's operator, and no open range.
func TestParseCurrentValue_NotAnOperand(t *testing.T) {
	for _, src := range []string{`[..xs, 1]`, `[..-1]`, `[1, ..]`, `{..p, a: 1}`, `{.., a: 1}`} {
		if got := olds(parseExpr(t, src)); len(got) != 0 {
			t.Errorf("%q: parsed %d `old` values", src, len(got))
		}
	}
	if _, ok := parseExpr(t, `a..b`).(*ast.RangeLit); !ok {
		t.Errorf("a..b is not a range")
	}
	for _, src := range []string{`..5`, `f(..x)`} {
		if err := parseError(t, src); !strings.Contains(err.Error(), "open-ended ranges have been removed") {
			t.Errorf("%q: %v", src, err)
		}
	}
}
